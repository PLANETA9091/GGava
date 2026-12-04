public class Arrays {
    public static void main(String[] a) {
        int[] xs = {5, 3, 9, 1, 7};
        System.out.println(xs.length);
        java.util.Arrays.sort(xs);
        System.out.println(java.util.Arrays.toString(xs));
        int[] ys = new int[3];
        System.out.println(ys[0]);
        ys[2] = 9;
        System.out.println(ys[2]);
        try { ys[3] = 1; } catch (ArrayIndexOutOfBoundsException e) { System.out.println("aioobe:" + e.getMessage()); }
        try { xs[-1] = 1; } catch (ArrayIndexOutOfBoundsException e) { System.out.println("neg"); }
        long[] ls = {1L, 2L, 3L};
        System.out.println(java.util.Arrays.toString(ls));
        double[] ds = {1.5, 2.25};
        System.out.println(java.util.Arrays.toString(ds));
        boolean[] bs = new boolean[2];
        bs[1] = true;
        System.out.println(bs[0] + "/" + bs[1]);
        char[] cs = {'h', 'i'};
        System.out.println(new String(cs));
        byte[] bytes = {(byte) 200, 0, (byte) -1};
        System.out.println(bytes[0] + "," + bytes[2]);
        short[] shorts = {300, -300};
        System.out.println(shorts[0] + shorts[1]);
        String[] names = {"b", "a", "c"};
        java.util.Arrays.sort(names);
        System.out.println(java.util.Arrays.toString(names));
        int[][] grid = new int[2][3];
        grid[1][2] = 6;
        System.out.println(grid[1][2] + "," + grid[0][0] + "," + grid.length + "," + grid[1].length);
        int[][] tri = { {1}, {2, 3}, {4, 5, 6} };
        int sum = 0;
        for (int[] row : tri) for (int v : row) sum += v;
        System.out.println(sum);
        int[][][] cube = new int[2][2][2];
        cube[1][1][1] = 42;
        System.out.println(cube[1][1][1]);
        System.out.println(tri[1][1]);
        Object[] objs = new Object[2];
        objs[0] = "s";
        objs[1] = Integer.valueOf(3);
        System.out.println(objs[0] + "/" + objs[1]);
        try { ((Integer) objs[0]).intValue(); } catch (ClassCastException e) { System.out.println("cce"); }
        int[] copy = java.util.Arrays.copyOf(xs, 7);
        System.out.println(java.util.Arrays.toString(copy));
        System.out.println(java.util.Arrays.toString(java.util.Arrays.copyOfRange(xs, 1, 4)));
        System.out.println(java.util.Arrays.equals(xs, copy));
        int[] src = {1, 2, 3, 4, 5};
        int[] dst = new int[5];
        System.arraycopy(src, 1, dst, 0, 4);
        System.out.println(java.util.Arrays.toString(dst));
        System.arraycopy(src, 0, src, 1, 4);
        System.out.println(java.util.Arrays.toString(src));
        String[] strs = new String[2];
        System.out.println(strs[0]);
        System.out.println(java.util.Arrays.toString(strs));
        int[] neg = null;
        try { neg[0] = 1; } catch (NullPointerException e) { System.out.println("npe-arr"); }
        try { int[] bad = new int[-2]; } catch (NegativeArraySizeException e) { System.out.println("nase"); }
        Object o = xs;
        System.out.println(o instanceof int[]);
        System.out.println(o instanceof Object);
        int[] back = (int[]) o;
        System.out.println(back[0]);
        System.out.println(xs instanceof Object);
    }
}
