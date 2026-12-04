import java.util.Random;
public class Sort {
    public static void main(String[] a) {
        int n = 100000;
        int[] xs = new int[n];
        Random r = new Random(42);
        for (int i = 0; i < n; i++) xs[i] = r.nextInt();
        java.util.Arrays.sort(xs);
        System.out.println(xs[0] + xs[n / 2] + xs[n - 1]);
    }
}
