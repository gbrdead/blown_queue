package test.org.voidland.concurrent.queue;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Random;
import java.util.Set;
import java.util.concurrent.BrokenBarrierException;
import java.util.concurrent.CyclicBarrier;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;

import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.voidland.concurrent.queue.BlownQueue;

import com.google.common.util.concurrent.Uninterruptibles;


public abstract class BlownQueueTest
{
    private static final int MAX_SIZE = 5;
    
    private BlownQueue<Long> queue;
    
    
    @BeforeEach
    public void initQueue()
        throws Exception
    {
        this.queue = this.createQueue(BlownQueueTest.MAX_SIZE);
    }
    
    protected abstract BlownQueue<Long> createQueue(int maxSize)
        throws Exception;
    
    
    @Test
    public void test()
        throws Exception
    {
        Random randomGen = new Random(System.currentTimeMillis());
        Set<Long> portions = Collections.synchronizedSet(new HashSet<>());
        Set<Long> retrievedPortions = Collections.synchronizedSet(new HashSet<>());
        
        int PRODUCER_COUNT = BlownQueueTest.MAX_SIZE * 10;
        int CONSUMER_COUNT = BlownQueueTest.MAX_SIZE * 10;
        List<Thread> producers = new ArrayList<>(PRODUCER_COUNT);
        List<Thread> consumers = new ArrayList<>(CONSUMER_COUNT);
        
        CyclicBarrier producersBarrier = new CyclicBarrier(PRODUCER_COUNT + 1);
        for (int i = 0; i < PRODUCER_COUNT; i++)
        {
            Thread producer = new Thread(() ->
            {
                Set<Long> myPortions = new HashSet<>();
                
                while (myPortions.size() < BlownQueueTest.MAX_SIZE * 10)
                {
                    long portion = randomGen.nextLong();
                    if (portions.add(portion))
                    {
                        myPortions.add(portion);
                    }
                }
                
                try
                {
                    producersBarrier.await();
                }
                catch (InterruptedException | BrokenBarrierException e)
                {
                    throw new RuntimeException(e);
                }
                
                for (long portion : myPortions)
                {
                    try
                    {
                        BlownQueueTest.this.queue.addPortion(portion);
                    }
                    catch (InterruptedException e)
                    {
                        throw new RuntimeException(e);
                    }
                }
            });
            producers.add(producer);
            producer.start();
        }
        
        assertEquals(0, this.queue.getSize());
        producersBarrier.await();
        while (this.queue.getSize() == 0);

        for (int i = 0; i < CONSUMER_COUNT; i++)
        {
            Thread consumer = new Thread(() ->
            {
                while (true)
                {
                    Long portion;
                    try
                    {
                        portion = BlownQueueTest.this.queue.retrievePortion();
                    }
                    catch (InterruptedException e)
                    {
                        throw new RuntimeException(e);
                    }
                    if (portion == null)
                    {
                        break;
                    }
                    retrievedPortions.add(portion);
                }
            });
            consumers.add(consumer);
            consumer.start();
        }
        
        for (Thread producer : producers)
        {
            Uninterruptibles.joinUninterruptibly(producer);
        }
        
        this.queue.stopConsumers();
        for (Thread consumer : consumers)
        {
            Uninterruptibles.joinUninterruptibly(consumer);
        }
        
        assertEquals(portions, retrievedPortions);
    }
    
    @Test
    public void testConsumerBlocking()
        throws Exception
    {
        Thread consumer = new Thread(() ->
        {
            try
            {
                BlownQueueTest.this.queue.retrievePortion();
            }
            catch (InterruptedException e)
            {
                throw new RuntimeException(e);
            }
        });
        consumer.start();
        Uninterruptibles.sleepUninterruptibly(100, TimeUnit.MILLISECONDS);
        
        assertEquals(Thread.State.WAITING, consumer.getState());
        
        this.queue.addPortion(0l);
        consumer.join();
    }
    
    @Test
    public void testProducerBlocking()
        throws Exception
    {
        AtomicBoolean producerDone = new AtomicBoolean(false);
        
        Thread producer = new Thread(() ->
        {
            try
            {
                for (int i = 0; i <= BlownQueueTest.this.queue.getMaxSize(); i++)
                {
                    BlownQueueTest.this.queue.addPortion(0l);
                }
                producerDone.set(true);
            }
            catch (InterruptedException e)
            {
                throw new RuntimeException(e);
            }
        });
        producer.start();
        
        Uninterruptibles.sleepUninterruptibly(1, TimeUnit.SECONDS);
        
        assertFalse(producerDone.get());
        
        this.queue.retrievePortion();
        producer.join();
    }

    @Test
    public void testMisc()
        throws Exception
    {
        assertTrue(this.queue.getMaxSize() <= BlownQueueTest.MAX_SIZE);
        assertThrows(NullPointerException.class, () ->
        {
            this.queue.addPortion(null);
        });
    }
    
    @Test
    public void testMultipleMutexesDeadlock()
        throws Exception
    {
        this.queue = this.createQueue(1);

        long COUNT = 1000000;
        long consumedPortions[] = new long[1];
        consumedPortions[0] = 0;
        
        Thread consumer = null;
        Thread producer = null;
        try
        {
            consumer = new Thread(() ->
            {
                try
                {
                    while (this.queue.retrievePortion() != null)
                    {
                        consumedPortions[0]++;
                    }
                }
                catch (InterruptedException e)
                {
                }
            });
            consumer.setDaemon(true);
            consumer.start();
            
            producer = new Thread(() ->
            {
                try
                {
                    for (long i = 0; i < COUNT; i++)
                    {
                        this.queue.addPortion(i);
                    }
                }
                catch (InterruptedException e)
                {
                }
            });
            producer.setDaemon(true);
            producer.start();
            
            producer.join(600000);
            assertFalse(producer.isAlive());
            
            this.queue.stopConsumers();
            
            consumer.join(600000);
            assertFalse(consumer.isAlive());
        }
        finally
        {
            if (consumer != null)
            {
                consumer.interrupt();
            }
            if (producer != null)
            {
                producer.interrupt();
            }
        }
        
        assertEquals(COUNT, consumedPortions[0]);
    }
}
