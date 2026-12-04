public class Recursion {
    static int depth(int n) {
        if (n == 0) return 0;
        return 1 + depth(n - 1);
    }
    static long ack(long m, long n) {
        if (m == 0) return n + 1;
        if (n == 0) return ack(m - 1, 1);
        return ack(m - 1, ack(m, n - 1));
    }
    public static void main(String[] args) {
        System.out.println(depth(1000));
        System.out.println(depth(5000));
        System.out.println(ack(2, 3));
        System.out.println(ack(3, 3));
        try {
            depth(100_000_000);
            System.out.println("no-soe");
        } catch (StackOverflowError e) {
            System.out.println("soe caught");
        }
        System.out.println("still alive");
        System.out.println(fibMemo(30, new long[31]));
    }
    static long fibMemo(int n, long[] memo) {
        if (n < 2) return n;
        if (memo[n] != 0) return memo[n];
        return memo[n] = fibMemo(n - 1, memo) + fibMemo(n - 2, memo);
    }
}
