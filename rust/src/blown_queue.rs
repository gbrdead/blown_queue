#![allow(non_snake_case)]
#![allow(non_camel_case_types)]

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
    maxSize: isize
}

/// An [`MPMC_PortionQueue`] that internally uses a lock-free queue.
/// 
/// If any operation needs waiting, it will block and the CPU will be yielded to another thread.<br>
/// Blocking is performed as rarely and for as shortly as possible.<br>
/// 
/// Obtaining an instance of this queue can be done in one of the following ways:
/// 1. Using one of the predefined implementations by calling its corresponding factory method. So far, these are:<br>
/// - [`BlownQueue::createConcurrentBoundedBlownQueue`]
/// - [`BlownQueue::createConcurrentUnboundedBlownQueue`]
/// - [`BlownQueue::createCrossbeamArrayBlownQueue`]
/// - [`BlownQueue::createCrossbeamSegBlownQueue`]
/// - [`BlownQueue::createAsyncMPMC_BlownQueue`]
/// 2. Implementing [`NonBlockingQueue`] for the lock-free queue of your choice and directly calling the constructor [`BlownQueue::new`].
///
/// # Arguments
/// - `E` - the type of the portions (elements) in the queue
pub struct BlownQueue<E>
{
    sizes: CachePadded<Size>,
    
    mutex: CachePadded<Mutex<bool>>,
    notFullCondition: CachePadded<Condvar>,
    notEmptyCondition: CachePadded<Condvar>,
    
    aProducerIsWaiting: CachePadded<AtomicBool>,
    aConsumerIsWaiting: CachePadded<AtomicBool>,
    
    nonBlockingQueue: CachePadded<Box<dyn NonBlockingQueue<E>>>
}

impl<E: Send + Sync + 'static> BlownQueue<E>
{
    /// Creates a [`BlownQueue`] backed by a [`concurrent_queue::ConcurrentQueue::bounded`].
    ///
    /// # Arguments
    /// - `E` - the type of the portions (elements) in the queue
    /// - `maxSize` - the maximum number of portions in the queue
    ///
    /// # Returns
    /// the created [`BlownQueue`]
    pub fn createConcurrentBoundedBlownQueue(maxSize: usize) -> Self
    {
        let nonBlockingQueue: Box<dyn NonBlockingQueue<E>> = Box::new(ConcurrentQueue::<E>::bounded(maxSize));
        BlownQueue::new(maxSize, nonBlockingQueue)
    }
    
    /// Creates a [`BlownQueue`] backed by a [`concurrent_queue::ConcurrentQueue::unbounded`].
    ///
    /// # Arguments
    /// - `E` - the type of the portions (elements) in the queue
    /// - `maxSize` - the maximum number of portions in the queue; may be exceeded occasionally by up to the number of producer threads
    ///
    /// # Returns
    /// the created [`BlownQueue`]
    pub fn createConcurrentUnboundedBlownQueue(maxSize: usize) -> Self
    {
        let nonBlockingQueue: Box<dyn NonBlockingQueue<E>> = Box::new(ConcurrentQueue::<E>::unbounded(maxSize));
        BlownQueue::new(maxSize, nonBlockingQueue)
    }

    /// Creates a [`BlownQueue`] backed by a [`crossbeam_queue::ArrayQueue`].
    ///
    /// # Arguments
    /// - `E` - the type of the portions (elements) in the queue
    /// - `maxSize` - the maximum number of portions in the queue
    ///
    /// # Returns
    /// the created [`BlownQueue`]
    pub fn createCrossbeamArrayBlownQueue(maxSize: usize) -> Self
    {
        let nonBlockingQueue: Box<dyn NonBlockingQueue<E>> = Box::new(CrossbeamArrayQueue::<E>::new(maxSize));
        BlownQueue::new(maxSize, nonBlockingQueue)
    }

    /// Creates a [`BlownQueue`] backed by a [`crossbeam_queue::SegQueue`].
    ///
    /// # Arguments
    /// - `E` - the type of the portions (elements) in the queue
    /// - `maxSize` - the maximum number of portions in the queue; may be exceeded occasionally by up to the number of producer threads
    ///
    /// # Returns
    /// the created [`BlownQueue`]
    pub fn createCrossbeamSegBlownQueue(maxSize: usize) -> Self
    {
        let nonBlockingQueue: Box<dyn NonBlockingQueue<E>> = Box::new(CrossbeamSegQueue::<E>::new(maxSize));
        BlownQueue::new(maxSize, nonBlockingQueue)
    }

    /// Creates a [`BlownQueue`] backed by an [`std::sync::mpmc`] channel.
    ///
    /// # Arguments
    /// - `E` - the type of the portions (elements) in the queue
    /// - `maxSize` - the maximum number of portions in the queue; may be exceeded occasionally by up to the number of producer threads
    ///
    /// # Returns
    /// the created [`BlownQueue`]
    pub fn createAsyncMPMC_BlownQueue(maxSize: usize) -> Self
    {
        let nonBlockingQueue: Box<dyn NonBlockingQueue<E>> = Box::new(AsyncMPMC_Queue::<E>::new(maxSize));
        BlownQueue::new(maxSize, nonBlockingQueue)
    }

    /// Creates a [`BlownQueue`].
    ///
    /// # Arguments
    /// - `maxSize` - the maximum number of portions in the queue; may be exceeded occasionally by up to the number of producer threads (but only if the wrapped queue is unbounded)
    /// - `nonBlockingQueue` - a wrapper for the backing lock-free queue
    ///
    /// # Returns
    /// the created [`BlownQueue`]
    pub fn new(maxSize: usize, nonBlockingQueue: Box<dyn NonBlockingQueue<E>>) -> Self
    {
        Self
        {
            sizes: CachePadded::new(
                Size
                {
                    size: AtomicIsize::new(0),
                    maxSize: isize::try_from(maxSize).unwrap_or(isize::MAX)
                }),
            mutex: CachePadded::new(Mutex::new(false)),
            notFullCondition: CachePadded::new(Condvar::new()),
            notEmptyCondition: CachePadded::new(Condvar::new()),
            aProducerIsWaiting: CachePadded::new(AtomicBool::new(false)),
            aConsumerIsWaiting: CachePadded::new(AtomicBool::new(false)),
            nonBlockingQueue: CachePadded::new(nonBlockingQueue)
        }
    }
    
    
    fn lockMutexIfNecessary<'a>(&'a self, lock: &mut Option<MutexGuard<'a, bool>>)
    {
        if lock.is_none()
        {
            let _ = lock.insert(self.mutex.lock().unwrap());
        }
    }
    
    fn notifyAllWaitingProducers<'a>(&'a self, lock: &mut Option<MutexGuard<'a, bool>>)
    {
        if self.aProducerIsWaiting.compare_exchange(true, false, Ordering::AcqRel, Ordering::Relaxed).is_ok()
        {
            self.lockMutexIfNecessary(lock);
            self.notFullCondition.notify_all();
        }        
    }
    
    fn notifyAllWaitingConsumers<'a>(&'a self, lock: &mut Option<MutexGuard<'a, bool>>)
    {
        if self.aConsumerIsWaiting.compare_exchange(true, false, Ordering::AcqRel, Ordering::Relaxed).is_ok()
        {
            self.lockMutexIfNecessary(lock);
            self.notEmptyCondition.notify_all();
        }        
    }

    fn waitOnCondition(cond: &Condvar, lock: &mut Option<MutexGuard<'_, bool>>)
    {
        let theLock : Option<MutexGuard<'_, bool>> = lock.take();
        let _ = lock.insert(cond.wait(theLock.unwrap()).unwrap());
    }
}

impl<E: Send + Sync + 'static> MPMC_PortionQueue<E> for BlownQueue<E>
{
    fn addPortion(&self, mut portion: E)
    {
        let mut lock: Option<MutexGuard<'_, bool>> = None;
        
        loop
        {
            if self.sizes.size.load(Ordering::Acquire) >= self.sizes.maxSize
            {
                self.lockMutexIfNecessary(&mut lock);
                
                loop
                {
                    let theOnlyWaitingProducer: bool = self.aProducerIsWaiting.compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed).is_ok();
                    
                    if self.sizes.size.load(Ordering::Acquire) < self.sizes.maxSize
                    {
                        if theOnlyWaitingProducer
                        {
                            self.aProducerIsWaiting.store(false, Ordering::Release);
                        }
                        break;
                    }
                    
                    BlownQueue::<E>::waitOnCondition(&self.notFullCondition, &mut lock);
                }
            }
            
            match self.nonBlockingQueue.tryEnqueue(portion)
            {
                Ok(_) => break,
                Err(error) => portion = error
            }
        }
        self.sizes.size.fetch_add(1, Ordering::Release);
        
        self.notifyAllWaitingConsumers(&mut lock);
    }
    
    fn retrievePortion(&self) -> Option<E>
    {
        let mut lock: Option<MutexGuard<'_, bool>> = None;
        
        let mut portion: Option<E> = self.nonBlockingQueue.tryDequeue();
        if portion.is_none()
        {
            self.lockMutexIfNecessary(&mut lock);
            
            loop
            {
                let theOnlyWaitingConsumer: bool = self.aConsumerIsWaiting.compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed).is_ok();
                
                portion = self.nonBlockingQueue.tryDequeue();
                if portion.is_some()
                {
                    if theOnlyWaitingConsumer
                    {
                        self.aConsumerIsWaiting.store(false, Ordering::Release);
                    }
                    break;
                }

                let workDone: bool = **lock.as_ref().unwrap();
                if workDone
                {
                    return None;
                }
                
                BlownQueue::<E>::waitOnCondition(&self.notEmptyCondition, &mut lock);
            }
        }
        // this->size may be 0 at this point. That is why it needs to be signed.        
        self.sizes.size.fetch_sub(1, Ordering::Release);
        
        self.notifyAllWaitingProducers(&mut lock);
        
        portion
    }
    
    fn stopConsumers(&self)
    {
        let mut workDone = self.mutex.lock().unwrap();
        *workDone = true;
        self.notEmptyCondition.notify_all();
    }
    
    fn getSize(&self) -> usize
    {
        usize::try_from(self.sizes.size.load(Ordering::Relaxed)).unwrap_or(0)
    }
    
    fn getMaxSize(&self) -> usize
    {
        usize::try_from(self.sizes.maxSize).unwrap()
    }
}
