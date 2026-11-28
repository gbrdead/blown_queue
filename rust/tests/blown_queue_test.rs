use blown_queue::BlownQueue;
use blown_queue::MpmcPortionQueue;
use rand::RngExt;
use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicI64;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::Barrier;
use std::thread;
use std::thread::JoinHandle;
use std::time::Duration;
use std::vec::Vec;


const MAX_SIZE: usize = 5;

macro_rules! blown_queue_tests
{
    ($name:ident, $blown_queue_creator:expr) =>
    {
        mod $name
        {
            use super::*;

            #[test]
            fn test()
            {
                let queue: Arc<dyn MpmcPortionQueue<i64>> = Arc::new(($blown_queue_creator)(MAX_SIZE));
                
                let portions: Arc<Mutex<HashSet<i64>>> = Arc::new(Mutex::new(HashSet::new()));
                let retrieved_portions: Arc<Mutex<HashSet<i64>>> = Arc::new(Mutex::new(HashSet::new()));
                
                const PRODUCER_COUNT: usize = MAX_SIZE * 10;
                const CONSUMER_COUNT: usize = MAX_SIZE * 10;
                let mut producers: Vec<JoinHandle<()>> = Vec::with_capacity(PRODUCER_COUNT);
                let mut consumers: Vec<JoinHandle<()>> = Vec::with_capacity(CONSUMER_COUNT);
                
                let producers_barrier: Arc<Barrier> = Arc::new(Barrier::new(PRODUCER_COUNT + 1));
                for _i in 0..PRODUCER_COUNT
                {
                    let portions: Arc<Mutex<HashSet<i64>>> = portions.clone();
                    let producers_barrier: Arc<Barrier> = producers_barrier.clone();
                    let queue: Arc<dyn MpmcPortionQueue<i64>> = queue.clone();
                                        
                    producers.push(thread::spawn(move ||
                    {
                        let mut random_gen = rand::rng();
                        let mut my_portions: HashSet<i64> = HashSet::<i64>::new();
                        
                        while my_portions.len() < MAX_SIZE * 10
                        {
                            let portion: i64 = random_gen.random();
                            if portions.lock().unwrap().insert(portion)
                            {
                                my_portions.insert(portion);
                            }
                        }
                        
                        producers_barrier.wait();
                        
                        for portion in &my_portions
                        {
                            queue.add_portion(*portion);
                        }
                    }));
                }

                assert_eq!(queue.get_size(), 0);
                producers_barrier.wait();
                while queue.get_size() == 0 {}
                
                for _i in 0..CONSUMER_COUNT
                {
                    let retrieved_portions: Arc<Mutex<HashSet<i64>>> = retrieved_portions.clone();
                    let queue: Arc<dyn MpmcPortionQueue<i64>> = queue.clone();
                                        
                    consumers.push(thread::spawn(move ||
                    {
                        while true
                        {
                            match queue.retrieve_portion()
                            {
                                None =>
                                {
                                    break;    
                                }
                                Some(portion) =>
                                {
                                    retrieved_portions.lock().unwrap().insert(portion);
                                }
                            };
                        }
                    }));
                }
                
                for producer in &mut producers.into_iter()
                {
                    let _ = producer.join().unwrap();
                }
                
                queue.stop_consumers();
                for consumer in &mut consumers.into_iter()
                {
                    let _ = consumer.join().unwrap();
                }
                
                assert_eq!(*portions.lock().unwrap(), *retrieved_portions.lock().unwrap());
            }
            
            #[test]
            fn test_consumer_blocking()
            {
                let queue: Arc<dyn MpmcPortionQueue<i64>> = Arc::new(($blown_queue_creator)(MAX_SIZE));
                
                let consumer_done: Arc<AtomicBool> = Arc::new(AtomicBool::new(false));
                                
                let consumer: JoinHandle<()> = 
                {
                    let queue: Arc<dyn MpmcPortionQueue<i64>> = queue.clone();
                    let consumer_done: Arc<AtomicBool> = consumer_done.clone(); 
                    
                    thread::spawn(move ||
                    {
                        let _ = queue.retrieve_portion();
                        consumer_done.store(true, Ordering::Release);
                    })
                };
                thread::sleep(Duration::from_millis(100));
                
                assert_eq!(consumer_done.load(Ordering::Acquire), false);
                
                queue.add_portion(0);
                consumer.join().unwrap();
            }
            
            #[test]
            fn test_producer_blocking()
            {
                let queue: Arc<dyn MpmcPortionQueue<i64>> = Arc::new(($blown_queue_creator)(MAX_SIZE));
                
                let producer_done: Arc<AtomicBool> = Arc::new(AtomicBool::new(false));
                                
                let producer: JoinHandle<()> = 
                {
                    let queue: Arc<dyn MpmcPortionQueue<i64>> = queue.clone();
                    let producer_done: Arc<AtomicBool> = producer_done.clone(); 
                    
                    thread::spawn(move ||
                    {
                        for _i in 0..=queue.get_max_size()
                        {
                            queue.add_portion(0);
                        }
                        producer_done.store(true, Ordering::Release);
                    })
                };
                thread::sleep(Duration::from_secs(1));
                
                assert_eq!(producer_done.load(Ordering::Acquire), false);
                
                let _ = queue.retrieve_portion();
                producer.join().unwrap();
            }
            
            #[test]
            fn test_misc()
            {
                let queue: Arc<dyn MpmcPortionQueue<i64>> = Arc::new(($blown_queue_creator)(MAX_SIZE));
                assert!(queue.get_max_size() <= MAX_SIZE);
            }
            
            #[test]
            fn test_multiple_mutexes_deadlock()
            {
                let queue: Arc<dyn MpmcPortionQueue<i64>> = Arc::new(($blown_queue_creator)(1));
                
                let consumer_mutex: Arc<Mutex<()>> = Arc::new(Mutex::new(()));
                let consumer_condition: Arc<Condvar> = Arc::new(Condvar::new());
                let producer_mutex: Arc<Mutex<()>> = Arc::new(Mutex::new(()));
                let producer_condition: Arc<Condvar> = Arc::new(Condvar::new());
                
                const COUNT: i64 = 1000000;
                let consumed_portions: Arc<AtomicI64> = Arc::new(AtomicI64::new(0));
                
                {
                    let consumer_lock = consumer_mutex.lock().unwrap();
                    let producer_lock = producer_mutex.lock().unwrap();
                    
                    let consumer: JoinHandle<()> =
                    { 
                        let queue: Arc<dyn MpmcPortionQueue<i64>> = queue.clone();
                        let consumer_mutex: Arc<Mutex<()>> = consumer_mutex.clone();
                        let consumer_condition: Arc<Condvar> = consumer_condition.clone();
                        let consumed_portions: Arc<AtomicI64> = consumed_portions.clone();
                        
                        thread::spawn(move ||
                        {
                            while queue.retrieve_portion().is_some()
                            {
                                consumed_portions.fetch_add(1, Ordering::Release);
                            }
                            {
                                let _consumer_lock = consumer_mutex.lock().unwrap();
                                consumer_condition.notify_one();
                            }
                        })
                    };
                    
                    let producer: JoinHandle<()> =
                    { 
                        let queue: Arc<dyn MpmcPortionQueue<i64>> = queue.clone();
                        let producer_mutex: Arc<Mutex<()>> = producer_mutex.clone();
                        let producer_condition: Arc<Condvar> = producer_condition.clone();
                        
                        thread::spawn(move ||
                        {
                            for i in 0..COUNT
                            {
                                queue.add_portion(i);
                            }
                            {
                                let _producer_lock = producer_mutex.lock().unwrap();
                                producer_condition.notify_one();
                            }
                        })
                    };
                    
                    let producer_status = producer_condition.wait_timeout(producer_lock, Duration::from_secs(600)).unwrap();
                    assert_eq!(producer_status.1.timed_out(), false);
                    producer.join().unwrap();
                    
                    queue.stop_consumers();
                    
                    let consumer_status = consumer_condition.wait_timeout(consumer_lock, Duration::from_secs(600)).unwrap();
                    assert_eq!(consumer_status.1.timed_out(), false);
                    consumer.join().unwrap();
                }
                
                assert_eq!(consumed_portions.load(Ordering::Acquire), COUNT);
            }
            
            #[test]
            fn test_size_underflow()
            {
                let queue: Arc<dyn MpmcPortionQueue<i64>> = Arc::new(($blown_queue_creator)(1));
                
                const COUNT: i64 = 1000000;
                
                let stop_watcher: Arc<AtomicBool> = Arc::new(AtomicBool::new(false));
                let size_watcher: JoinHandle<bool> =
                { 
                    let queue: Arc<dyn MpmcPortionQueue<i64>> = queue.clone();
                    let stop_watcher: Arc<AtomicBool> = stop_watcher.clone(); 
                    
                    thread::spawn(move ||
                    {
                        let max_queue_size: usize = queue.get_max_size();
                        while !stop_watcher.load(Ordering::Acquire)
                        {
                            if queue.get_size() > max_queue_size + 1 /* 1 is the producer count */
                            {
                                return true;
                            }
                        }
                        false
                    })
                };

                let producer: JoinHandle<()> =
                { 
                    let queue: Arc<dyn MpmcPortionQueue<i64>> = queue.clone();
                    
                    thread::spawn(move ||
                    {
                        for i in 0..COUNT
                        {
                            queue.add_portion(i);
                        }
                    })
                };
                
                let consumer: JoinHandle<()> =
                { 
                    let queue: Arc<dyn MpmcPortionQueue<i64>> = queue.clone();
                    
                    thread::spawn(move ||
                    {
                        while queue.retrieve_portion().is_some()
                        {
                        }
                    })
                };
                
                producer.join().unwrap();
                queue.stop_consumers();
                consumer.join().unwrap();
                
                stop_watcher.store(true, Ordering::Release);
                let underflow_occurred: bool = size_watcher.join().unwrap();
                assert!(!underflow_occurred);
            }
        }
    };
}

blown_queue_tests!(concurrent_bounded, BlownQueue::create_concurrent_bounded_blown_queue);
blown_queue_tests!(concurrent_unbounded, BlownQueue::create_concurrent_unbounded_blown_queue);
blown_queue_tests!(crossbeam_array, BlownQueue::create_crossbeam_array_blown_queue);
blown_queue_tests!(crossbeam_seg, BlownQueue::create_crossbeam_seg_blown_queue);
blown_queue_tests!(asymc_mpmc, BlownQueue::create_async_mpmc_channel_blown_queue);
