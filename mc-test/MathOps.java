public class MathOps {
    public static void main(String[] args) {
        // integer arithmetic and wrapping
        int big = Integer.MAX_VALUE;
        System.out.println(big + 1);
        int small = Integer.MIN_VALUE;
        System.out.println(small - 1);
        System.out.println(-small);

        // division semantics
        System.out.println(7 / 2);
        System.out.println(-7 / 2);
        System.out.println(7 % 2);
        System.out.println(-7 % 2);
        System.out.println(Integer.MIN_VALUE / -1);

        // bit ops
        int a = 0b1010;
        int b = 0b0110;
        System.out.println(a & b);
        System.out.println(a | b);
        System.out.println(a ^ b);
        System.out.println(~a);
        System.out.println(1 << 10);
        System.out.println(-16 >> 2);
        System.out.println(-16 >>> 28);
        System.out.println(1 << 31);
        System.out.println(1L << 40);

        // long arithmetic
        long big1 = Long.MAX_VALUE;
        System.out.println(big1 + 1);
        System.out.println(big1 * 2);
        long product = 1_000_000L * 1_000_000L;
        System.out.println(product);

        // mixed int/long
        int i = 1_000_000;
        long l = i * i;
        System.out.println(l);
        long l2 = (long) i * i;
        System.out.println(l2);

        // floating point
        System.out.println(0.1 + 0.2);
        System.out.println(1.0 / 3.0);
        System.out.println(10 % 3.0);
        System.out.println(1.0 / 0.0);
        System.out.println(-1.0 / 0.0);
        System.out.println(0.0 / 0.0);
        float f = 1.0f / 3.0f;
        System.out.println(f > 0.33f && f < 0.34f);

        // Math
        System.out.println(Math.abs(-5));
        System.out.println(Math.max(3, 9));
        System.out.println(Math.min(-2, -9));
        System.out.println(Math.max(2.5, 2.25));
        System.out.println(Math.floor(2.7));
        System.out.println(Math.ceil(2.1));
        System.out.println(Math.round(2.5));
        System.out.println(Math.round(-2.5));
        System.out.println(Math.sqrt(144.0));
        System.out.println(Math.pow(2, 10));
        System.out.println(Math.abs(Integer.MIN_VALUE));

        // integer/long bounds and parsing
        System.out.println(Integer.MAX_VALUE);
        System.out.println(Integer.MIN_VALUE);
        System.out.println(Long.MAX_VALUE);
        System.out.println(Integer.parseInt("12345"));
        System.out.println(Integer.parseInt("-42"));
        System.out.println(Integer.parseInt("ff", 16));
        System.out.println(Integer.parseInt("777", 8));
        System.out.println(Long.parseLong("9000000000"));
        System.out.println(Integer.toString(255, 16));
        System.out.println(Integer.toBinaryString(10));
        System.out.println(Integer.toHexString(255));
        try {
            Integer.parseInt("12x3");
        } catch (NumberFormatException e) {
            System.out.println("nfe");
        }

        // shifts on negative longs
        long neg = -1L;
        System.out.println(neg >>> 1);
        System.out.println(neg >> 1);

        // char arithmetic
        char ch = 'a';
        ch += 2;
        System.out.println(ch);
        System.out.println((int) 'A');
        System.out.println((char) 90);

        // comparisons
        System.out.println(Integer.compare(5, 3));
        System.out.println(Integer.compare(3, 5));
        System.out.println(Double.compare(1.0, 1.0));
        System.out.println(Long.compare(1L, 2L));
    }
}
