#include "voidland/blown_queue/BlownQueue.hpp"

#include <gtest/gtest.h>
#include <memory>
#include <random>
#include <ctime>
#include <climits>
#include <unordered_set>
#include <mutex>
#include <vector>
#include <thread>
#include <barrier>
#include <condition_variable>


using namespace voidland::concurrent::queue;


namespace test::voidland::concurrent::queue
{


template <typename E>
class BlownQueueCreator
{
public:
    virtual ~BlownQueueCreator()
    {
    }

    virtual std::unique_ptr<BlownQueue<E>> createBlownQueue(std::size_t maxSize) = 0;
};


#ifdef HAVE_ATOMIC_QUEUE

template <typename E>
class AtomicBlownQueueCreator :
        public BlownQueueCreator<E>
{
public:
    std::unique_ptr<BlownQueue<E>> createBlownQueue(std::size_t maxSize) override
    {
        return createAtomicBlownQueue<E>(maxSize);
    }
};

#endif


#ifdef HAVE_MOODYCAMEL_CONCURRENT_QUEUE

template <typename E>
class ConcurrentBlownQueueCreator :
        public BlownQueueCreator<E>
{
public:
    std::unique_ptr<BlownQueue<E>> createBlownQueue(std::size_t maxSize) override
    {
        return createConcurrentBlownQueue<E>(maxSize);
    }
};

#endif


#ifdef HAVE_BOOST_LOCKFREE

template <typename E>
class LockfreeBlownQueueCreator :
        public BlownQueueCreator<E>
{
public:
    std::unique_ptr<BlownQueue<E>> createBlownQueue(std::size_t maxSize) override
    {
        return createLockfreeBlownQueue<E>(maxSize);
    }
};

#endif


#ifdef HAVE_XENIUM

template <typename E>
class MichaelScottBlownQueueCreator :
        public BlownQueueCreator<E>
{
public:
    std::unique_ptr<BlownQueue<E>> createBlownQueue(std::size_t maxSize) override
    {
        return createMichaelScottBlownQueue<E>(maxSize);
    }
};

template <typename E>
class RamalheteBlownQueueCreator :
        public BlownQueueCreator<E>
{
public:
    std::unique_ptr<BlownQueue<E>> createBlownQueue(std::size_t maxSize) override
    {
        return createRamalheteBlownQueue<E>(maxSize);
    }
};

template <typename E>
class VyukovBlownQueueCreator :
        public BlownQueueCreator<E>
{
public:
    std::unique_ptr<BlownQueue<E>> createBlownQueue(std::size_t maxSize) override
    {
        return createVyukovBlownQueue<E>(maxSize);
    }
};

#endif



template <typename T>
class BlownQueueTest :
        public testing::Test
{
protected:

    inline static const std::size_t MAX_SIZE = 5;

    std::unique_ptr<BlownQueue<long>> queue;


    void SetUp() override
    {
        this->queue = T().createBlownQueue(BlownQueueTest::MAX_SIZE);
    }
};

using BlownQueueCreators = testing::Types<
#ifdef HAVE_ATOMIC_QUEUE
    AtomicBlownQueueCreator<long>
#endif

#ifdef HAVE_MOODYCAMEL_CONCURRENT_QUEUE
#    if defined(HAVE_ATOMIC_QUEUE)
    ,
#    endif
    ConcurrentBlownQueueCreator<long>
#endif

#ifdef HAVE_BOOST_LOCKFREE
#    if defined(HAVE_ATOMIC_QUEUE) || defined(HAVE_MOODYCAMEL_CONCURRENT_QUEUE)
    ,
#    endif
    LockfreeBlownQueueCreator<long>
#endif

#ifdef HAVE_XENIUM
#    if defined(HAVE_ATOMIC_QUEUE) || defined(HAVE_MOODYCAMEL_CONCURRENT_QUEUE) || defined(HAVE_BOOST_LOCKFREE)
    ,
#    endif
    MichaelScottBlownQueueCreator<long>,
    RamalheteBlownQueueCreator<long>,
    VyukovBlownQueueCreator<long>
#endif
>;

TYPED_TEST_SUITE(BlownQueueTest, BlownQueueCreators);


TYPED_TEST(BlownQueueTest, test)
{
    std::default_random_engine generator(time(0));
    std::uniform_int_distribution<long> distribution(LONG_MIN, LONG_MAX);

    std::unordered_set<long> portions;
    std::mutex portionsMutex;

    std::unordered_set<long> retrievedPortions;
    std::mutex retrievedPortionsMutex;

    const std::size_t PRODUCER_COUNT = BlownQueueTest<TypeParam>::MAX_SIZE * 10;
    std::size_t CONSUMER_COUNT = BlownQueueTest<TypeParam>::MAX_SIZE * 10;
    std::vector<std::thread> producers;
    std::vector<std::thread> consumers;

    std::barrier producersBarrier(PRODUCER_COUNT + 1);
    for (std::size_t i = 0; i < PRODUCER_COUNT; i++)
    {
        producers.emplace_back(std::thread
        {
            [this, &distribution, &generator, &portions, &portionsMutex, &producersBarrier]
            {
                std::unordered_set<long> myPortions;
                {
                    std::lock_guard<std::mutex> portionsMutexLock(portionsMutex);
                    while (myPortions.size() < BlownQueueTest<TypeParam>::MAX_SIZE * 10)
                    {
                        long portion = distribution(generator);
                        if (portions.insert(portion).second)
                        {
                            myPortions.insert(portion);
                        }
                    }
                }

                producersBarrier.arrive_and_wait();
                for (long portion : myPortions)
                {
                    this->queue->addPortion(portion);
                }
            }
        });
    }

    ASSERT_EQ(this->queue->getSize(), 0);
    producersBarrier.arrive_and_wait();
    while (this->queue->getSize() == 0);

    for (std::size_t i = 0; i < CONSUMER_COUNT; i++)
    {
        consumers.emplace_back(std::thread
        {
            [this, &retrievedPortions, &retrievedPortionsMutex]
            {
                while (true)
                {
                    std::optional<long> portion = this->queue->retrievePortion();
                    if (!portion.has_value())
                    {
                        break;
                    }
                    {
                        std::lock_guard<std::mutex> retrievedPortionsLock(retrievedPortionsMutex);
                        retrievedPortions.insert(*portion);
                    }
                }
            }
        });
    }

    for (std::thread& producer : producers)
    {
        producer.join();
    }

    this->queue->stopConsumers();
    for (std::thread& consumer : consumers)
    {
        consumer.join();
    }

    ASSERT_EQ(portions, retrievedPortions);
}

TYPED_TEST(BlownQueueTest, testConsumerBlocking)
{
    std::atomic<bool> consumerDone(false);

    std::thread consumer
    {
        [this, &consumerDone]
        {
            this->queue->retrievePortion();
            consumerDone.store(true, std::memory_order_release);
        }
    };

    std::this_thread::sleep_for(std::chrono::milliseconds(100));

    ASSERT_EQ(consumerDone.load(std::memory_order_acquire), false);

    this->queue->addPortion(0l);
    consumer.join();
}

TYPED_TEST(BlownQueueTest, testProducerBlocking)
{
    std::atomic<bool> producerDone(false);

    std::thread producer
    {
        [this, &producerDone]
        {
            for (std::size_t i = 0; i <= this->queue->getMaxSize(); i++)
            {
                this->queue->addPortion(0l);
            }
            producerDone.store(true, std::memory_order_release);
        }
    };

    std::this_thread::sleep_for(std::chrono::seconds(1));

    ASSERT_EQ(producerDone.load(std::memory_order_acquire), false);

    this->queue->retrievePortion();
    producer.join();
}

TYPED_TEST(BlownQueueTest, testMisc)
{
    ASSERT_TRUE(this->queue->getMaxSize() <= BlownQueueTest<TypeParam>::MAX_SIZE);
}

TYPED_TEST(BlownQueueTest, testMultipleMutexesDeadlock)
{
    this->queue = TypeParam().createBlownQueue(1);

    std::mutex consumerMutex;
    std::condition_variable consumerCondition;
    std::mutex producerMutex;
    std::condition_variable producerCondition;

    const long COUNT = 1000000;
    std::atomic<long> consumedPortions(0);

    {
        std::unique_lock consumerLock(consumerMutex);
        std::unique_lock producerLock(producerMutex);

        std::thread consumer
        {
            [this, &consumedPortions, &consumerMutex, &consumerCondition]
            {
                while (this->queue->retrievePortion().has_value())
                {
                    consumedPortions++;
                }

                {
                    std::unique_lock consumerLock(consumerMutex);
                    consumerCondition.notify_one();
                }
            }
        };

        std::thread producer
        {
            [this, &producerMutex, &producerCondition]
            {
                for (long i = 0; i < COUNT; i++)
                {
                    this->queue->addPortion(i);
                }

                {
                    std::unique_lock producerLock(producerMutex);
                    producerCondition.notify_one();
                }
            }
        };

        std::cv_status producerStatus = producerCondition.wait_for(producerLock, std::chrono::milliseconds(600000));
        ASSERT_EQ(producerStatus, std::cv_status::no_timeout);
        producer.join();

        this->queue->stopConsumers();

        std::cv_status consumerStatus = consumerCondition.wait_for(consumerLock, std::chrono::milliseconds(600000));
        ASSERT_EQ(consumerStatus, std::cv_status::no_timeout);
        consumer.join();
    }

    ASSERT_EQ(consumedPortions, COUNT);
}

TYPED_TEST(BlownQueueTest, testSizeUnderflow)
{
    this->queue = TypeParam().createBlownQueue(1);

    const long COUNT = 1000000;

    std::atomic<bool> stopWatcher(false);
    std::atomic<bool> underflowOccurred(false);
    std::thread sizeWatcher
    {
        [this, &stopWatcher, &underflowOccurred]
        {
            size_t maxQueueSize = this->queue->getMaxSize();
            while (!stopWatcher.load(std::memory_order_acquire))
            {
                if (this->queue->getSize() > maxQueueSize + 1 /* 1 is the producer count */)
                {
                    underflowOccurred.store(true, std::memory_order_release);
                    return;
                }
            }
            underflowOccurred.store(false, std::memory_order_release);
        }
    };

    std::thread producer
    {
        [this]
        {
            for (long i = 0; i < COUNT; i++)
            {
                this->queue->addPortion(i);
            }
        }
    };

    std::thread consumer
    {
        [this]
        {
            while (this->queue->retrievePortion().has_value());
        }
    };

    producer.join();
    this->queue->stopConsumers();
    consumer.join();

    stopWatcher.store(true, std::memory_order_release);
    sizeWatcher.join();
    ASSERT_FALSE(underflowOccurred.load(std::memory_order_acquire));
}


}    // namespace test::voidland::concurrent::queue
