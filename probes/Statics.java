public class Statics {
    static int counter;
    static final int CONST = 10 * 10;
    static int[] shared = new int[3];
    static String greeting;

    static {
        counter = 5;
        greeting = "static-init";
        shared[1] = 7;
        System.out.println("clinit ran");
    }

    static class Lazy {
        static int lazyValue = init();
        static int init() {
            System.out.println("lazy clinit");
            return 99;
        }
    }

    interface WithConst {
        int MAGIC = 42;
        // static method in interface
        static int doubleIt(int x) { return x * 2; }
    }

    static class Nested implements WithConst {
        int instanceState = WithConst.MAGIC;
    }

    public static void main(String[] args) {
        System.out.println(counter);
        System.out.println(CONST);
        System.out.println(greeting);
        System.out.println(shared[1]);
        counter++;
        System.out.println(counter);

        // lazy clinit on first touch
        System.out.println("before lazy");
        System.out.println(Lazy.lazyValue);

        System.out.println(Nested.MAGIC);
        System.out.println(new Nested().instanceState);
        System.out.println(WithConst.doubleIt(21));

        // static method dispatch
        System.out.println(staticAdd(2, 3));
        System.out.println(Statics.staticAdd(4, 5));

        // static vs instance field shadowing
        InstanceVsStatic a = new InstanceVsStatic();
        InstanceVsStatic b = new InstanceVsStatic();
        a.inst = 1;
        b.inst = 2;
        InstanceVsStatic.stat = 10;
        InstanceVsStatic.stat = InstanceVsStatic.stat + 5;
        System.out.println(a.inst + "," + b.inst + "," + InstanceVsStatic.stat);
        System.out.println(a.stat); // reads the static via instance ref
    }

    static int staticAdd(int a, int b) {
        return a + b;
    }
}

class InstanceVsStatic {
    static int stat;
    int inst;
}
