public class Statics {
    static int count = initCount();
    static final String GREETING = "hello";
    static final double RATE = 0.25;
    static final int[] TABLE = { 1, 2, 3 };
    static {
        System.out.println("clinit1 count=" + count);
        count += 100;
    }
    static int initCount() { System.out.println("initCount called"); return 42; }
    static {
        System.out.println("clinit2 count=" + count);
    }
    static int nextId() { return ++count; }
    public static void main(String[] args) {
        System.out.println(GREETING);
        System.out.println(RATE);
        System.out.println(TABLE[2]);
        System.out.println(nextId());
        System.out.println(nextId());
        System.out.println(count);
        Singleton s1 = Singleton.INSTANCE;
        Singleton s2 = Singleton.INSTANCE;
        System.out.println(s1 == s2);
        System.out.println(s1.id);
        System.out.println(StaticChild.S);
    }
    static class Singleton {
        static final Singleton INSTANCE = new Singleton();
        int id = 7;
        Singleton() { System.out.println("singleton ctor"); }
    }
}
class StaticParent {
    static int S = 11;
}
class StaticChild extends StaticParent {
    static { System.out.println("child clinit"); }
}
