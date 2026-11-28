/// A multi-producer multi-consumer bounded and waiting portion queue.<br>
/// This trait does not specify the type of synchronization of the queue.<br>
///
/// # Examples
/// General usage pattern:
/// ```rust,ignore
/// use std::sync::Arc;
///
/// let queue: Arc<dyn MpmcPortionQueue<E>> = Arc::new(...);
///
/// ...  // Active use of the queue.
///
/// queue.stop_consumers();
/// // Each consumer will get an empty portion and should interpret this as a signal to stop using the queue.
/// ```
/// If you have an unrelated mechanism of terminating the consumers then calling [`Self::stop_consumers`]
/// is not necessary. Just stop using the queue when it is empty.
///
/// # Arguments
/// - `E` - the type of the portions (elements) in the queue
pub trait MpmcPortionQueue<E> : Send + Sync
{
    ///
    /// Adds a portion to the queue by copying it, waiting for the queue to become non-full if necessary.
    ///
    /// # Arguments
    /// - `portion` - the portion (element) to be added
    fn add_portion(&self, portion: E);
    
    /// Retrieves a portion from the queue, waiting for the queue to become non-empty if necessary.
    ///
    /// Returns [`None`] if the queue's work is done. After a consumer receives a [`None`] portion it must never call this method again.
    ///
    /// # Returns
    /// the retrieved portion (element); [`None`] if the queue is empty and no more portions will ever be added to it
    fn retrieve_portion(&self) -> Option<E>;
    
    /// Makes sure that all consumers that have called or may call [`Self::retrieve_portion`] get a [`None`] portion instead of waiting.
    ///
    /// The portions that are already in the queue will be consumed first.
    /// After calling this method no new portions should be added to the queue.
    fn stop_consumers(&self);
    
    /// Returns an approximation of the number of portions in the queue.
    ///
    /// This method should be used only for logging.
    ///
    /// # Returns
    /// the size of the queue at some moment shortly before the method returns
    fn get_size(&self) -> usize;
    
    /// Returns the targeted maximum size of the queue.
    ///
    /// The queue may exceed this size occasionally by just a few elements.
    ///
    /// # Returns
    /// the maximum size of the queue
    fn get_max_size(&self) -> usize;
}
