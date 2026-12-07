// CPU-bound benchmark: deterministic arithmetic through the interpreter.
// Prints a checksum so ggava vs HotSpot can also be diffed for correctness.
public class Bench {
    static int fib(int n) {
        if (n < 2) return n;
        return fib(n - 1) + fib(n - 2);
    }

    public static void main(String[] args) {
        int sum = 0;
        for (int i = 0; i < 2_000_000; i++) {
            sum += i % 7;
        }
        int f = fib(24);
        long pow = 1;
        for (int i = 0; i < 62; i++) {
            pow *= 3; // wraps around, deterministic
        }
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < 50_000; i++) {
            sb.append(i % 10);
        }
        System.out.println("sum=" + sum + " fib=" + f + " pow=" + pow + " len=" + sb.length());
    }
}
