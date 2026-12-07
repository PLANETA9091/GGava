import java.util.*;

public class Arrays1 {
    public static void main(String[] args) {
        int[] a = {5, 3, 9, 1, 7};
        Arrays.sort(a);
        System.out.println(Arrays.toString(a));

        int[] copy = Arrays.copyOf(a, 7);
        System.out.println(Arrays.toString(copy));

        int[] range = Arrays.copyOfRange(a, 1, 4);
        System.out.println(Arrays.toString(range));

        int[] filled = new int[4];
        Arrays.fill(filled, 8);
        System.out.println(Arrays.toString(filled));

        System.out.println(Arrays.equals(a, a.clone()));

        int[] manual = new int[5];
        System.arraycopy(a, 0, manual, 0, 5);
        System.out.println(Arrays.toString(manual));

        // 2D arrays
        int[][] grid = new int[3][2];
        grid[2][1] = 42;
        System.out.println(grid[2][1]);
        System.out.println(grid[0][0]);
        System.out.println(grid.length);
        System.out.println(grid[1].length);

        int[][] literal = {{1, 2}, {3, 4, 5}};
        System.out.println(literal[1][2]);
        System.out.println(literal.length);

        // object arrays + covariance
        String[] names = {"alpha", "beta"};
        Object[] objs = names;
        objs[0] = "gamma";
        System.out.println(names[0]);

        try {
            Object[] bad = names;
            bad[0] = Integer.valueOf(1);
        } catch (ArrayStoreException e) {
            System.out.println("ase caught");
        }

        // char arrays
        char[] hello = {'h', 'e', 'l', 'l', 'o'};
        System.out.println(new String(hello));
        Arrays.sort(hello);
        System.out.println(new String(hello));

        // arrays of arrays via new
        int[][] tri = new int[3][];
        for (int i = 0; i < 3; i++) {
            tri[i] = new int[i + 1];
            for (int j = 0; j <= i; j++) tri[i][j] = i * 10 + j;
        }
        for (int[] row : tri) {
            System.out.println(Arrays.toString(row));
        }

        // long/short/byte/boolean/float/double arrays
        long[] longs = {1L, -2L, 3L};
        System.out.println(longs[1]);
        short[] shorts = new short[2];
        shorts[1] = 300;
        System.out.println(shorts[1]);
        byte[] bytes = {(byte) 200, 1};
        System.out.println(bytes[0]);
        boolean[] bools = {true, false};
        System.out.println(bools[0] || bools[1]);
        float[] fs = {1.5f};
        System.out.println(fs[0] > 1.0f);
        double[] ds = new double[3];
        ds[2] = 2.25;
        System.out.println(ds[2]);

        // binary search
        int[] sorted = {1, 3, 5, 7, 9};
        System.out.println(Arrays.binarySearch(sorted, 7));
        System.out.println(Arrays.binarySearch(sorted, 4));

        // asList
        List<String> view = Arrays.asList("p", "q", "r");
        System.out.println(view.size());
        System.out.println(view.get(2));

        // bounds
        try {
            int[] small = new int[2];
            small[5] = 0;
        } catch (ArrayIndexOutOfBoundsException e) {
            System.out.println("oob");
        }
        try {
            int[] neg = new int[-1];
        } catch (NegativeArraySizeException e) {
            System.out.println("neg");
        }
    }
}
