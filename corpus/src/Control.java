public class Control {
    static int fib(int n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }
    public static void main(String[] a) {
        for (int i = 0; i < 5; i++) System.out.print(fib(i) + " ");
        System.out.println();
        int x = 5;
        switch (x) {
            case 1: System.out.println("one"); break;
            case 5: System.out.println("five"); break;
            default: System.out.println("other");
        }
        switch (x) {
            case 5 -> System.out.println("arrow five");
            default -> System.out.println("arrow other");
        }
        String s = "beta";
        switch (s) {
            case "alpha": System.out.println("A"); break;
            case "beta": System.out.println("B"); break;
            default: System.out.println("?");
        }
        int i = 0;
        do { i += 2; } while (i < 6);
        System.out.println(i);
        int j = 10;
        while (true) { j--; if (j == 7) break; }
        System.out.println(j);
        outer:
        for (int k = 0; k < 3; k++) {
            for (int m = 0; m < 3; m++) {
                if (m == 2) continue outer;
                if (k == 2) break outer;
                System.out.print(k + "" + m + " ");
            }
        }
        System.out.println();
        long big = 0;
        for (long p = 1; p <= 1_000_000L; p *= 10) big += p;
        System.out.println(big);
        boolean t = true, f = false;
        System.out.println(t && !f);
        System.out.println(t || f);
        System.out.println(!t);
        int cmp = x > 3 ? 1 : 0;
        System.out.println(cmp);
        int v = 0;
        for (int n : new int[]{3, 1, 2}) v = v * 10 + n;
        System.out.println(v);
    }
}
