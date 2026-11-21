#![allow(non_snake_case)]
#![allow(non_camel_case_types)]


use blown_queue::BlownQueue;
use blown_queue::MPMC_PortionQueue;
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
    ($name:ident, $blownQueueCreator:expr) =>
    {
        mod $name
        {
            use super::*;

            #[test]
            fn test()
            {
                let queue: Arc<dyn MPMC_PortionQueue<i64>> = Arc::new(($blownQueueCreator)(MAX_SIZE));
                
                let portions: Arc<Mutex<HashSet<i64>>> = Arc::new(Mutex::new(HashSet::new()));
                let retrievedPortions: Arc<Mutex<HashSet<i64>>> = Arc::new(Mutex::new(HashSet::new()));
                
                const PRODUCER_COUNT: usize = MAX_SIZE * 10;
                const CONSUMER_COUNT: usize = MAX_SIZE * 10;
                let mut producers: Vec<JoinHandle<()>> = Vec::with_capacity(PRODUCER_COUNT);
                let mut consumers: Vec<JoinHandle<()>> = Vec::with_capacity(CONSUMER_COUNT);
                
                let producersBarrier: Arc<Barrier> = Arc::new(Barrier::new(PRODUCER_COUNT + 1));
                for _i in 0..PRODUCER_COUNT
                {
                    let portions: Arc<Mutex<HashSet<i64>>> = portions.clone();
                    let producersBarrier: Arc<Barrier> = producersBarrier.clone();
                    let queue: Arc<dyn MPMC_PortionQueue<i64>> = queue.clone();
                                        
                    producers.push(thread::spawn(move ||
                    {
                        let mut randomGen = rand::rng();
                        let mut myPortions: HashSet<i64> = HashSet::<i64>::new();
                        
                        while myPortions.len() < MAX_SIZE * 10
                        {
                            let portion: i64 = randomGen.random();
                            if portions.lock().unwrap().insert(portion)
                            {
                                myPortions.insert(portion);
                            }
                        }
                        
                        producersBarrier.wait();
                        
                        for portion in &myPortions
                        {
                            queue.addPortion(*portion);
                        }
                    }));
                }

                assert_eq!(queue.getSize(), 0);
                producersBarrier.wait();
                while queue.getSize() == 0 {}
                
                for _i in 0..CONSUMER_COUNT
                {
                    let retrievedPortions: Arc<Mutex<HashSet<i64>>> = retrievedPortions.clone();
                    let queue: Arc<dyn MPMC_PortionQueue<i64>> = queue.clone();
                                        
                    consumers.push(thread::spawn(move ||
                    {
                        while true
                        {
                            match queue.retrievePortion()
                            {
                                None =>
                                {
                                    break;    
                                }
                                Some(portion) =>
                                {
                                    retrievedPortions.lock().unwrap().insert(portion);
                                }
                            };
                        }
                    }));
                }
                
                for producer in &mut producers.into_iter()
                {
                    let _ = producer.join().unwrap();
                }
                
                queue.stopConsumers();
                for consumer in &mut consumers.into_iter()
                {
                    let _ = consumer.join().unwrap();
                }
                
                assert_eq!(*portions.lock().unwrap(), *retrievedPortions.lock().unwrap());
            }
            
            #[test]
            fn testConsumerBlocking()
            {
                let queue: Arc<dyn MPMC_PortionQueue<i64>> = Arc::new(($blownQueueCreator)(MAX_SIZE));
                
                let consumerDone: Arc<AtomicBool> = Arc::new(AtomicBool::new(false));
                                
                let consumer: JoinHandle<()> = 
                {
                    let queue: Arc<dyn MPMC_PortionQueue<i64>> = queue.clone();
                    let consumerDone: Arc<AtomicBool> = consumerDone.clone(); 
                    
                    thread::spawn(move ||
                    {
                        let _ = queue.retrievePortion();
                        consumerDone.store(true, Ordering::Release);
                    })
                };
                thread::sleep(Duration::from_millis(100));
                
                assert_eq!(consumerDone.load(Ordering::Acquire), false);
                
                queue.addPortion(0);
                consumer.join().unwrap();
            }
            
            #[test]
            fn testProducerBlocking()
            {
                let queue: Arc<dyn MPMC_PortionQueue<i64>> = Arc::new(($blownQueueCreator)(MAX_SIZE));
                
                let producerDone: Arc<AtomicBool> = Arc::new(AtomicBool::new(false));
                                
                let producer: JoinHandle<()> = 
                {
                    let queue: Arc<dyn MPMC_PortionQueue<i64>> = queue.clone();
                    let producerDone: Arc<AtomicBool> = producerDone.clone(); 
                    
                    thread::spawn(move ||
                    {
                        for _i in 0..=queue.getMaxSize()
                        {
                            queue.addPortion(0);
                        }
                        producerDone.store(true, Ordering::Release);
                    })
                };
                thread::sleep(Duration::from_secs(1));
                
                assert_eq!(producerDone.load(Ordering::Acquire), false);
                
                let _ = queue.retrievePortion();
                producer.join().unwrap();
            }
            
            #[test]
            fn testMisc()
            {
                let queue: Arc<dyn MPMC_PortionQueue<i64>> = Arc::new(($blownQueueCreator)(MAX_SIZE));
                assert!(queue.getMaxSize() <= MAX_SIZE);
            }
            
            #[test]
            fn testMultipleMutexesDeadlock()
            {
                let queue: Arc<dyn MPMC_PortionQueue<i64>> = Arc::new(($blownQueueCreator)(1));
                
                let consumerMutex: Arc<Mutex<()>> = Arc::new(Mutex::new(()));
                let consumerCondition: Arc<Condvar> = Arc::new(Condvar::new());
                let producerMutex: Arc<Mutex<()>> = Arc::new(Mutex::new(()));
                let producerCondition: Arc<Condvar> = Arc::new(Condvar::new());
                
                const COUNT: i64 = 1000000;
                let consumedPortions: Arc<AtomicI64> = Arc::new(AtomicI64::new(0));
                
                {
                    let consumerLock = consumerMutex.lock().unwrap();
                    let producerLock = producerMutex.lock().unwrap();
                    
                    let consumer: JoinHandle<()> =
                    { 
                        let queue: Arc<dyn MPMC_PortionQueue<i64>> = queue.clone();
                        let consumerMutex: Arc<Mutex<()>> = consumerMutex.clone();
                        let consumerCondition: Arc<Condvar> = consumerCondition.clone();
                        let consumedPortions: Arc<AtomicI64> = consumedPortions.clone();
                        
                        thread::spawn(move ||
                        {
                            while queue.retrievePortion().is_some()
                            {
                                consumedPortions.fetch_add(1, Ordering::Release);
                            }
                            {
                                let _consumerLock = consumerMutex.lock().unwrap();
                                consumerCondition.notify_one();
                            }
                        })
                    };
                    
                    let producer: JoinHandle<()> =
                    { 
                        let queue: Arc<dyn MPMC_PortionQueue<i64>> = queue.clone();
                        let producerMutex: Arc<Mutex<()>> = producerMutex.clone();
                        let producerCondition: Arc<Condvar> = producerCondition.clone();
                        
                        thread::spawn(move ||
                        {
                            for i in 0..COUNT
                            {
                                queue.addPortion(i);
                            }
                            {
                                let _producerLock = producerMutex.lock().unwrap();
                                producerCondition.notify_one();
                            }
                        })
                    };
                    
                    let producerStatus = producerCondition.wait_timeout(producerLock, Duration::from_secs(600)).unwrap();
                    assert_eq!(producerStatus.1.timed_out(), false);
                    producer.join().unwrap();
                    
                    queue.stopConsumers();
                    
                    let consumerStatus = consumerCondition.wait_timeout(consumerLock, Duration::from_secs(600)).unwrap();
                    assert_eq!(consumerStatus.1.timed_out(), false);
                    consumer.join().unwrap();
                }
                
                assert_eq!(consumedPortions.load(Ordering::Acquire), COUNT);
            }
            
            #[test]
            fn testSizeUnderflow()
            {
                let queue: Arc<dyn MPMC_PortionQueue<i64>> = Arc::new(($blownQueueCreator)(1));
                
                const COUNT: i64 = 1000000;
                
                let stopWatcher: Arc<AtomicBool> = Arc::new(AtomicBool::new(false));
                let sizeWatcher: JoinHandle<bool> =
                { 
                    let queue: Arc<dyn MPMC_PortionQueue<i64>> = queue.clone();
                    let stopWatcher: Arc<AtomicBool> = stopWatcher.clone(); 
                    
                    thread::spawn(move ||
                    {
                        let maxQueueSize: usize = queue.getMaxSize();
                        while !stopWatcher.load(Ordering::Acquire)
                        {
                            if queue.getSize() > maxQueueSize + 1 /* 1 is the producer count */
                            {
                                return true;
                            }
                        }
                        false
                    })
                };

                let producer: JoinHandle<()> =
                { 
                    let queue: Arc<dyn MPMC_PortionQueue<i64>> = queue.clone();
                    
                    thread::spawn(move ||
                    {
                        for i in 0..COUNT
                        {
                            queue.addPortion(i);
                        }
                    })
                };
                
                let consumer: JoinHandle<()> =
                { 
                    let queue: Arc<dyn MPMC_PortionQueue<i64>> = queue.clone();
                    
                    thread::spawn(move ||
                    {
                        while queue.retrievePortion().is_some()
                        {
                        }
                    })
                };
                
                producer.join().unwrap();
                queue.stopConsumers();
                consumer.join().unwrap();
                
                stopWatcher.store(true, Ordering::Release);
                let underflowOccurred: bool = sizeWatcher.join().unwrap();
                assert!(!underflowOccurred);
            }
        }
    };
}

blown_queue_tests!(concurrent_bounded, BlownQueue::createConcurrentBoundedBlownQueue);
blown_queue_tests!(concurrent_unbounded, BlownQueue::createConcurrentUnboundedBlownQueue);
blown_queue_tests!(crossbeam_array, BlownQueue::createCrossbeamArrayBlownQueue);
blown_queue_tests!(crossbeam_seg, BlownQueue::createCrossbeamSegBlownQueue);
blown_queue_tests!(asymc_mpmc, BlownQueue::createAsyncMPMC_BlownQueue);
