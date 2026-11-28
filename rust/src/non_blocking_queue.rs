use core::option::Option;
use std::result::Result;
use std::sync::mpmc::channel;
use std::sync::mpmc::Sender;
use std::sync::mpmc::Receiver;
use crossbeam_queue::ArrayQueue;
use crossbeam_queue::SegQueue;


/// A thin wrapper of a lock-free queue.
///
/// Its methods must not block (or wait in any other fashion) under any circumstances.
///
/// The wrapped queue may be bounded or not.
/// If bounded, use the same maximum size as the one passed to [`BlownQueue::new`].
///
/// # Arguments
/// - `E` - the type of the elements in the queue
pub trait NonBlockingQueue<E> : Send + Sync
{
    /// Attempts to add an element to the queue.
    ///
    /// This method must never block.
    ///
    /// If the wrapped queue is unbounded, this method is expected to always return [`Ok`].
    ///
    /// # Arguments
    /// - `element` - the element to be added
    ///
    /// # Returns
    /// [`Ok`] if the element was added successfully; [`Err`] containing `element` if the maximum size of the queue would be exceeded
    fn try_enqueue(&self, element: E) -> Result<(), E>;
    
    /// Attempts to retrieve an element from the queue.
    ///
    /// This method must never block.
    ///
    /// # Returns
    /// the retrieved element; [`None`] if the queue is empty
    fn try_dequeue(&self) -> Option<E>;
}



struct ConcurrentQueue<E>
{
    queue: concurrent_queue::ConcurrentQueue<E>
}

impl<E> ConcurrentQueue<E>
{
    pub fn bounded(max_size: usize) -> Self
    {
        Self
        {
            queue: concurrent_queue::ConcurrentQueue::<E>::bounded(max_size)
        }
    }
    
    pub fn unbounded(_max_size: usize) -> Self
    {
        Self
        {
            queue: concurrent_queue::ConcurrentQueue::<E>::unbounded()
        }
    }
}

impl<E: Send + Sync> NonBlockingQueue<E> for ConcurrentQueue<E>
{
    fn try_enqueue(&self, element: E) -> Result<(), E>
    {
        match self.queue.push(element)
        {
            Ok(_) => Ok(()),
            Err(error) => Err(error.into_inner())
        }
    }
    
    fn try_dequeue(&self) -> Option<E>
    {
        match self.queue.pop()
        {
            Ok(element) => Some(element),
            Err(_) => None
        }
    }
}



struct CrossbeamArrayQueue<E>
{
    queue: ArrayQueue<E>
}

impl<E> CrossbeamArrayQueue<E>
{
    pub fn new(max_size: usize) -> Self
    {
        Self
        {
            queue: ArrayQueue::<E>::new(max_size)
        }
    }
}

impl<E: Send + Sync> NonBlockingQueue<E> for CrossbeamArrayQueue<E>
{
    fn try_enqueue(&self, element: E) -> Result<(), E>
    {
        self.queue.push(element)
    }
    
    fn try_dequeue(&self) -> Option<E>
    {
        self.queue.pop()
    }
}



struct CrossbeamSegQueue<E>
{
    queue: SegQueue<E>
}

impl<E> CrossbeamSegQueue<E>
{
    pub fn new(_max_size: usize) -> Self
    {
        Self
        {
            queue: SegQueue::<E>::new()
        }
    }
}

impl<E: Send + Sync> NonBlockingQueue<E> for CrossbeamSegQueue<E>
{
    fn try_enqueue(&self, element: E) -> Result<(), E>
    {
        self.queue.push(element);
        Ok(())
    }
    
    fn try_dequeue(&self) -> Option<E>
    {
        self.queue.pop()
    }
}



struct AsyncMpmcChannelQueue<E>
{
    sender: Sender<E>,
    receiver: Receiver<E>
}

impl<E> AsyncMpmcChannelQueue<E>
{
    pub fn new(_max_size: usize) -> Self
    {
        let (sender, receiver): (Sender<E>, Receiver<E>) = channel::<E>();
        Self
        {
            sender: sender,
            receiver: receiver
        }
    }
}

impl<E: Send + Sync> NonBlockingQueue<E> for AsyncMpmcChannelQueue<E>
{
    fn try_enqueue(&self, element: E) -> Result<(), E>
    {
        let _ = self.sender.send(element);
        Ok(())
    }
    
    fn try_dequeue(&self) -> Option<E>
    {
        match self.receiver.try_recv()
        {
            Ok(element) => Some(element),
            Err(_) => None
        }
    }
}
