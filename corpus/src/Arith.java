public class Arith {
    public static void main(String[] a) {
        // int edge cases
        int max = Integer.MAX_VALUE, min = Integer.MIN_VALUE;
        System.out.println(max + 1);
        System.out.println(min - 1);
        System.out.println(max * 2);
        System.out.println(min / -1);
        System.out.println(min % -1);
        System.out.println(-7 / 2);
        System.out.println(-7 % 2);
        System.out.println(7 / -2);
        System.out.println(7 % -2);
        try { int z = 1 / 0; System.out.println(z); } catch (ArithmeticException e) { System.out.println("div0:" + e.getMessage()); }
        try { int z = 1 % 0; System.out.println(z); } catch (ArithmeticException e) { System.out.println("rem0:" + e.getMessage()); }
        // shifts
        System.out.println(-1 >>> 28);
        System.out.println(min >> 3);
        System.out.println(1 << 31);
        System.out.println(1 << 33);
        // long
        long lmax = Long.MAX_VALUE;
        System.out.println(lmax + 1);
        System.out.println(lmax * 2);
        System.out.println(9007199254740993L);
        System.out.println(-9007199254740993L);
        System.out.println(100L / 7);
        System.out.println(100L % 7);
        System.out.println(lmax / -1);
        try { long z = 1L / 0; } catch (ArithmeticException e) { System.out.println("ldiv0"); }
        // float/double
        System.out.println(1.0 / 3.0);
        System.out.println(1.0f / 3.0f);
        System.out.println(2.0 / 3.0 * 3.0);
        System.out.println(1e300 * 1e300);
        System.out.println(-1e300 * 1e300);
        System.out.println(0.0 / 0.0);
        System.out.println(1.0 / 0.0);
        System.out.println(-1.0 / 0.0);
        System.out.println(1.0 % 0.5);
        System.out.println(-7.5 % 2.0);
        System.out.println(0.0 / -1.0);
        System.out.println(1e7 + 0.5);
        System.out.println(9999999.0);
        System.out.println(0.001);
        System.out.println(0.0001);
        System.out.println(123.456e10);
        System.out.println(4.9E-324);
        System.out.println(1.7976931348623157E308);
        // conversions
        System.out.println((int) 3.99);
        System.out.println((int) -3.99);
        System.out.println((int) 1e300);
        System.out.println((int) (0.0 / 0.0));
        System.out.println((long) 1e18);
        System.out.println((byte) 300);
        System.out.println((short) 70000);
        System.out.println((char) 65601);
        System.out.println((int) (char) -1);
        System.out.println((float) 1e300);
        // mixed
        System.out.println(1 + 2L);
        System.out.println((long) Integer.MAX_VALUE * 2);
        System.out.println('a' + 1);
        System.out.println((char) ('a' + 1));
        byte b = (byte) 127; b++; System.out.println(b);
    }
}
