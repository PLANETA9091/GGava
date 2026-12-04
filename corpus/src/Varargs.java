public class Varargs {
    static int sum(int... nums) {
        int t = 0;
        for (int n : nums) t += n;
        return t;
    }
    static String join(String sep, Object... parts) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < parts.length; i++) {
            if (i > 0) sb.append(sep);
            sb.append(parts[i]);
        }
        return sb.toString();
    }
    static void f(int required, String... opts) { System.out.println(required + ":" + opts.length); }
    public static void main(String[] args) {
        System.out.println(sum());
        System.out.println(sum(1));
        System.out.println(sum(1, 2, 3, 4));
        System.out.println(join("-", "a", "b", 3, true));
        System.out.println(join(",", new Object[]{"x", "y"}));
        f(1);
        f(2, "a");
        f(3, "a", "b", "c");
        int[] arr = {5, 6, 7};
        System.out.println(sum(arr));
        System.out.println(join("|"));
    }
}
