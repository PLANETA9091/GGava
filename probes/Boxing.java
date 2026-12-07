public class Boxing {
    public static void main(String[] args) {
        // valueOf cache identity
        Integer a = Integer.valueOf(127);
        Integer b = Integer.valueOf(127);
        System.out.println(a == b);

        Integer c = Integer.valueOf(128);
        Integer d = Integer.valueOf(128);
        System.out.println(c == d);

        Integer e = 100;
        Integer f = 100;
        System.out.println(e == f);

        // unboxing arithmetic
        Integer g = 10;
        Integer h = 20;
        System.out.println(g + h);
        System.out.println(g * h);
        System.out.println(g < h);
        System.out.println(g.equals(10));
        System.out.println(g.equals(h));

        // mixed comparisons
        long lv = 10L;
        System.out.println(g == 10);
        System.out.println(lv == g);

        // parsing and converting
        Integer parsed = Integer.valueOf("999");
        System.out.println(parsed + 1);
        System.out.println(parsed.intValue());
        System.out.println(parsed.longValue());
        System.out.println(parsed.doubleValue());

        Long l = 5000L;
        System.out.println(l + 5);
        System.out.println(l > 4999L);

        Double dv = 1.5;
        System.out.println(dv * 2);
        System.out.println(dv.intValue());

        Boolean bb = true;
        System.out.println(!bb);
        Character ch = 'A';
        System.out.println(ch + 1);

        // null handling
        Integer nullInt = null;
        try {
            int boom = nullInt + 1;
        } catch (NullPointerException ne) {
            System.out.println("npe on unbox");
        }
        System.out.println(nullInt == null);

        // integer cache bounds
        System.out.println(Integer.valueOf(-128) == Integer.valueOf(-128));
        System.out.println(Integer.valueOf(-129) == Integer.valueOf(-129));

        // long/double boxes in maps
        java.util.Map<Integer, String> m = new java.util.HashMap<>();
        m.put(1000, "k");
        System.out.println(m.get(1000));
        System.out.println(m.get(1001));
        System.out.println(m.containsKey(1000));

        // boxing in varargs
        System.out.println(sum(1, 2, 3, 4));
        System.out.println(sum());

        // character digits
        System.out.println(Character.digit('9', 10));
        System.out.println(Character.digit('a', 16));
        System.out.println(Character.digit('z', 36));
    }

    static int sum(int... vals) {
        int t = 0;
        for (int v : vals) t += v;
        return t;
    }
}
