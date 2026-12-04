import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicInteger;

public class Threads25 {
    public static void main(String[] args) throws Exception {
        sharedList();
        atomicCounter();
        latch();
        chm();
        threadMeta();
    }

    static void sharedList() throws Exception {
        List<Integer> shared = Collections.synchronizedList(new ArrayList<>());
        Runnable a = () -> { for (int i = 0; i < 500; i++) shared.add(i); };
        Runnable b = () -> { for (int i = 500; i < 1000; i++) shared.add(i); };
        Thread t1 = new Thread(a);
        Thread t2 = new Thread(b);
        t1.start(); t2.start();
        t1.join(); t2.join();
        long total = 0;
        for (int v : shared) total += v;
        System.out.println(shared.size() + " " + total);
    }

    static void atomicCounter() throws Exception {
        AtomicInteger c = new AtomicInteger();
        Runnable inc = () -> { for (int i = 0; i < 100; i++) c.incrementAndGet(); };
        Thread t = new Thread(inc);
        t.start(); t.join();
        c.addAndGet(50);
        System.out.println(c.get() + " " + c.compareAndSet(150, 200) + " " + c.get());
    }

    static void latch() throws Exception {
        CountDownLatch latch = new CountDownLatch(2);
        List<String> log = Collections.synchronizedList(new ArrayList<>());
        Thread w1 = new Thread(() -> { log.add("w1"); latch.countDown(); });
        Thread w2 = new Thread(() -> { log.add("w2"); latch.countDown(); });
        w1.start(); w2.start();
        latch.await();
        System.out.println(log.size() + " " + latch.getCount());
        Thread d = new Thread(() -> log.add("d"));
        d.start(); d.join();
        System.out.println(d.isAlive() + " " + log.get(log.size() - 1));
    }

    static void chm() throws Exception {
        ConcurrentHashMap<String, Integer> m = new ConcurrentHashMap<>();
        m.put("k1", 10);
        m.putIfAbsent("k2", 20);
        m.computeIfAbsent("k3", k -> 30);
        System.out.println(m.size() + " " + m.get("k1") + " " + m.getOrDefault("zz", -1));
        Thread t = new Thread(() -> m.put("k4", 40));
        t.start(); t.join();
        System.out.println(m.size() + " " + m.get("k4"));
    }

    static void threadMeta() throws Exception {
        Thread main = Thread.currentThread();
        Thread t = new Thread(() -> { }, "worker-1");
        System.out.println(t.getName());
        t.setDaemon(true);
        t.start(); t.join();
        System.out.println(main.getName() + " " + t.isAlive());
        Runnable r = () -> { };
        Thread plain = new Thread(r);
        System.out.println(plain.getState().name());
        plain.start(); plain.join();
        System.out.println(plain.getState().name());
    }
}
