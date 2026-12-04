import java.util.Random;
public class Random2 {
    public static void main(String[] args) {
        Random r = new Random(42);
        System.out.println(r.nextInt());
        System.out.println(r.nextInt());
        System.out.println(r.nextInt(100));
        System.out.println(r.nextInt(100));
        System.out.println(r.nextInt(1));
        System.out.println(r.nextLong());
        System.out.println(r.nextDouble());
        System.out.println(r.nextDouble());
        System.out.println(r.nextFloat());
        System.out.println(r.nextBoolean());
        Random r2 = new Random(0);
        int ones = 0;
        for (int i = 0; i < 100; i++) if (r2.nextBoolean()) ones++;
        System.out.println(ones);
        Random r3 = new Random(-9000000000000000000L);
        System.out.println(r3.nextInt(7));
        System.out.println(r3.nextInt(1000));
        r3.setSeed(42);
        System.out.println(r3.nextInt(10));
        Random r4 = new Random(7);
        int sum = 0;
        for (int i = 0; i < 1000; i++) sum += r4.nextInt(6) + 1;
        System.out.println(sum);
        try { new Random(1).nextInt(0); } catch (IllegalArgumentException e) { System.out.println("bound"); }
    }
}
