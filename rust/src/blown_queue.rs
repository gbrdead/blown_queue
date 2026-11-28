#![feature(mpmc_channel)]

//! This crate implements a <a href="https://github.com/gbrdead/blown_queue">BLocking Only When Necessary Queue</a>.
//! <br>
//! The entry point to the API is [BlownQueue].


include!("mpmc_portion_queue.rs");
include!("non_blocking_queue.rs");


use std::sync::atomic::AtomicIsize;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::sync::Condvar;
use crossbeam::utils::CachePadded;
use std::sync::MutexGuard;


struct Size
{
    size: AtomicIsize,
    max_size: isize
}

/// An [`MpmcPortionQueue`] that internally uses a lock-free queue.
/// 
/// If any operation needs waiting, it will block and the CPU will be yielded to another thread.<br>
/// Blocking is performed as rarely and for as shortly as possible.<br>
/// 
/// Obtaining an instance of this queue can be done in one of the following ways:
/// 1. Using one of the predefined implementations by calling its corresponding factory method. So far, these are:<br>
/// - [`BlownQueue::create_concurrent_bounded_blown_queue`]
/// - [`BlownQueue::create_concurrent_unbounded_blown_queue`]
/// - [`BlownQueue::create_crossbeam_array_blown_queue`]
/// - [`BlownQueue::create_crossbeam_seg_blown_queue`]
/// - [`BlownQueue::create_async_mpmc_channel_blown_queue`]
/// 2. Implementing [`NonBlockingQueue`] for the lock-free queue of your choice and directly calling the constructor [`BlownQueue::new`].
///
/// # Arguments
/// - `E` - the type of the portions (elements) in the queue
pub struct BlownQueue<E>
{
    sizes: CachePadded<Size>,
    
    mutex: CachePadded<Mutex<bool>>,
    not_full_condition: CachePadded<Condvar>,
    not_empty_condition: CachePadded<Condvar>,
    
    a_producer_is_waiting: CachePadded<AtomicBool>,
    a_consumer_is_waiting: CachePadded<AtomicBool>,
    
    non_blocking_queue: CachePadded<Box<dyn NonBlockingQueue<E>>>
}

impl<E: Send + Sync + 'static> BlownQueue<E>
{
    /// Creates a [`BlownQueue`] backed by a [`concurrent_queue::ConcurrentQueue::bounded`].
    ///
    /// # Arguments
    /// - `E` - the type of the portions (elements) in the queue
    /// - `max_size` - the maximum number of portions in the queue
    ///
    /// # Returns
    /// the created [`BlownQueue`]
    pub fn create_concurrent_bounded_blown_queue(max_size: usize) -> Self
    {
        let non_blocking_queue: Box<dyn NonBlockingQueue<E>> = Box::new(ConcurrentQueue::<E>::bounded(max_size));
        BlownQueue::new(max_size, non_blocking_queue)
    }
    
    /// Creates a [`BlownQueue`] backed by a [`concurrent_queue::ConcurrentQueue::unbounded`].
    ///
    /// # Arguments
    /// - `E` - the type of the portions (elements) in the queue
    /// - `max_size` - the maximum number of portions in the queue; may be exceeded occasionally by up to the number of producer threads
    ///
    /// # Returns
    /// the created [`BlownQueue`]
    pub fn create_concurrent_unbounded_blown_queue(max_size: usize) -> Self
    {
        let non_blocking_queue: Box<dyn NonBlockingQueue<E>> = Box::new(ConcurrentQueue::<E>::unbounded(max_size));
        BlownQueue::new(max_size, non_blocking_queue)
    }

    /// Creates a [`BlownQueue`] backed by a [`crossbeam_queue::ArrayQueue`].
    ///
    /// # Arguments
    /// - `E` - the type of the portions (elements) in the queue
    /// - `max_size` - the maximum number of portions in the queue
    ///
    /// # Returns
    /// the created [`BlownQueue`]
    pub fn create_crossbeam_array_blown_queue(max_size: usize) -> Self
    {
        let non_blocking_queue: Box<dyn NonBlockingQueue<E>> = Box::new(CrossbeamArrayQueue::<E>::new(max_size));
        BlownQueue::new(max_size, non_blocking_queue)
    }

    /// Creates a [`BlownQueue`] backed by a [`crossbeam_queue::SegQueue`].
    ///
    /// # Arguments
    /// - `E` - the type of the portions (elements) in the queue
    /// - `max_size` - the maximum number of portions in the queue; may be exceeded occasionally by up to the number of producer threads
    ///
    /// # Returns
    /// the created [`BlownQueue`]
    pub fn create_crossbeam_seg_blown_queue(max_size: usize) -> Self
    {
        let non_blocking_queue: Box<dyn NonBlockingQueue<E>> = Box::new(CrossbeamSegQueue::<E>::new(max_size));
        BlownQueue::new(max_size, non_blocking_queue)
    }

    /// Creates a [`BlownQueue`] backed by an [`std::sync::mpmc`] channel.
    ///
    /// # Arguments
    /// - `E` - the type of the portions (elements) in the queue
    /// - `max_size` - the maximum number of portions in the queue; may be exceeded occasionally by up to the number of producer threads
    ///
    /// # Returns
    /// the created [`BlownQueue`]
    pub fn create_async_mpmc_channel_blown_queue(max_size: usize) -> Self
    {
        let non_blocking_queue: Box<dyn NonBlockingQueue<E>> = Box::new(AsyncMpmcChannelQueue::<E>::new(max_size));
        BlownQueue::new(max_size, non_blocking_queue)
    }

    /// Creates a [`BlownQueue`].
    ///
    /// # Arguments
    /// - `max_size` - the maximum number of portions in the queue; may be exceeded occasionally by up to the number of producer threads (but only if the wrapped queue is unbounded)
    /// - `non_blocking_queue` - a wrapper for the backing lock-free queue
    ///
    /// # Returns
    /// the created [`BlownQueue`]
    pub fn new(max_size: usize, non_blocking_queue: Box<dyn NonBlockingQueue<E>>) -> Self
    {
        Self
        {
            sizes: CachePadded::new(
                Size
                {
                    size: AtomicIsize::new(0),
                    max_size: isize::try_from(max_size).unwrap_or(isize::MAX)
                }),
            mutex: CachePadded::new(Mutex::new(false)),
            not_full_condition: CachePadded::new(Condvar::new()),
            not_empty_condition: CachePadded::new(Condvar::new()),
            a_producer_is_waiting: CachePadded::new(AtomicBool::new(false)),
            a_consumer_is_waiting: CachePadded::new(AtomicBool::new(false)),
            non_blocking_queue: CachePadded::new(non_blocking_queue)
        }
    }
    
    
    fn lock_mutex_if_necessary<'a>(&'a self, lock: &mut Option<MutexGuard<'a, bool>>)
    {
        if lock.is_none()
        {
            let _ = lock.insert(self.mutex.lock().unwrap());
        }
    }
    
    fn notify_all_waiting_producers<'a>(&'a self, lock: &mut Option<MutexGuard<'a, bool>>)
    {
        if self.a_producer_is_waiting.compare_exchange(true, false, Ordering::AcqRel, Ordering::Relaxed).is_ok()
        {
            self.lock_mutex_if_necessary(lock);
            self.not_full_condition.notify_all();
        }        
    }
    
    fn notify_all_waiting_consumers<'a>(&'a self, lock: &mut Option<MutexGuard<'a, bool>>)
    {
        if self.a_consumer_is_waiting.compare_exchange(true, false, Ordering::AcqRel, Ordering::Relaxed).is_ok()
        {
            self.lock_mutex_if_necessary(lock);
            self.not_empty_condition.notify_all();
        }        
    }

    fn wait_on_condition(cond: &Condvar, lock: &mut Option<MutexGuard<'_, bool>>)
    {
        let the_lock : Option<MutexGuard<'_, bool>> = lock.take();
        let _ = lock.insert(cond.wait(the_lock.unwrap()).unwrap());
    }
}

impl<E: Send + Sync + 'static> MpmcPortionQueue<E> for BlownQueue<E>
{
    fn add_portion(&self, mut portion: E)
    {
        let mut lock: Option<MutexGuard<'_, bool>> = None;
        
        loop
        {
            if self.sizes.size.load(Ordering::Acquire) >= self.sizes.max_size
            {
                self.lock_mutex_if_necessary(&mut lock);
                
                loop
                {
                    let the_only_waiting_producer: bool = self.a_producer_is_waiting.compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed).is_ok();
                    
                    if self.sizes.size.load(Ordering::Acquire) < self.sizes.max_size
                    {
                        if the_only_waiting_producer
                        {
                            self.a_producer_is_waiting.store(false, Ordering::Release);
                        }
                        break;
                    }
                    
                    BlownQueue::<E>::wait_on_condition(&self.not_full_condition, &mut lock);
                }
            }
            
            match self.non_blocking_queue.try_enqueue(portion)
            {
                Ok(_) => break,
                Err(error) => portion = error
            }
        }
        self.sizes.size.fetch_add(1, Ordering::Release);
        
        self.notify_all_waiting_consumers(&mut lock);
    }
    
    fn retrieve_portion(&self) -> Option<E>
    {
        let mut lock: Option<MutexGuard<'_, bool>> = None;
        
        let mut portion: Option<E> = self.non_blocking_queue.try_dequeue();
        if portion.is_none()
        {
            self.lock_mutex_if_necessary(&mut lock);
            
            loop
            {
                let the_only_waiting_consumer: bool = self.a_consumer_is_waiting.compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed).is_ok();
                
                portion = self.non_blocking_queue.try_dequeue();
                if portion.is_some()
                {
                    if the_only_waiting_consumer
                    {
                        self.a_consumer_is_waiting.store(false, Ordering::Release);
                    }
                    break;
                }

                let work_done: bool = **lock.as_ref().unwrap();
                if work_done
                {
                    return None;
                }
                
                BlownQueue::<E>::wait_on_condition(&self.not_empty_condition, &mut lock);
            }
        }
        // this->size may be 0 at this point. That is why it needs to be signed.        
        self.sizes.size.fetch_sub(1, Ordering::Release);
        
        self.notify_all_waiting_producers(&mut lock);
        
        portion
    }
    
    fn stop_consumers(&self)
    {
        let mut work_done = self.mutex.lock().unwrap();
        *work_done = true;
        self.not_empty_condition.notify_all();
    }
    
    fn get_size(&self) -> usize
    {
        usize::try_from(self.sizes.size.load(Ordering::Relaxed)).unwrap_or(0)
    }
    
    fn get_max_size(&self) -> usize
    {
        usize::try_from(self.sizes.max_size).unwrap()
    }
}
