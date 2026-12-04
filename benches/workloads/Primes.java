public class Primes {
    public static void main(String[] a) {
        int n = 200000;
        boolean[] sieve = new boolean[n + 1];
        int count = 0;
        for (int i = 2; i <= n; i++) {
            if (!sieve[i]) {
                count++;
                for (long j = (long) i * i; j <= n; j += i) sieve[(int) j] = true;
            }
        }
        System.out.println(count);
    }
}
