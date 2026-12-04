import java.util.concurrent.locks.ReentrantReadWriteLock;

public class AqlRwl25 {
    public static void main(String[] args) {
        ReentrantReadWriteLock rwl = new ReentrantReadWriteLock();
        rwl.readLock().lock();
        rwl.readLock().unlock();
        System.out.println("read lock ok");
        rwl.writeLock().lock();
        rwl.writeLock().unlock();
        System.out.println("write lock ok");
        for (int i = 0; i < 1000; i++) {
            rwl.readLock().lock();
            rwl.readLock().unlock();
        }
        System.out.println("AQLRWL-OK " + rwl.getReadLockCount());
    }
}
