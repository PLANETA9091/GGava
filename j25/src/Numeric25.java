public class Numeric25 {
    public static void main(String[] args) {
        int big = Integer.MAX_VALUE;
        System.out.println(big + " " + (big + 1));
        long lh = 9007199254740993L;
        System.out.println(lh + " " + (lh / 3));

        System.out.println(Math.sqrt(2.0) + " " + Math.pow(2, 10));
        System.out.println(Math.floor(-3.7) + " " + Math.ceil(-3.7));
        System.out.println(Math.max(3, 7) + " " + Math.min(-3, -7));
        System.out.println(Integer.parseInt("12345") + " " + Integer.parseInt("-42"));
        System.out.println(Integer.parseInt("ff", 16) + " " + Long.parseLong("777", 8));
        System.out.println(Integer.toHexString(48879) + " " + Integer.toBinaryString(10));
        System.out.println(Integer.toString(255, 36));
        System.out.println(0b1010_1010 + " " + 0xCAFEBABE + " " + 0755);
        System.out.println((3 & 6) + " " + (3 | 6) + " " + (3 ^ 6) + " " + (~0));
        System.out.println((-16 >> 2) + " " + (-16 >>> 28) + " " + (1 << 31));
        System.out.println(Math.floorDiv(-7, 2) + " " + Math.floorMod(-7, 2));
        System.out.println(Math.abs(Integer.MIN_VALUE) + " " + Math.multiplyExact(3, 4));
        try { Math.addExact(Integer.MAX_VALUE, 1); } catch (ArithmeticException e) { System.out.println("overflow!"); }
        double d = 1.0 / 3.0;
        System.out.println(d + " " + (float) d);
        System.out.println((int) 3.99 + " " + (int) -3.99 + " " + (long) 1e18);
        System.out.println(Integer.MAX_VALUE + 1L > 0);
        System.out.println(Byte.MAX_VALUE + " " + Short.MAX_VALUE + " " + Character.MAX_VALUE);
        boolean b = 0.1 + 0.2 == 0.3;
        System.out.println(b + " " + (0.1 + 0.2));
        System.out.println(1.0e300 * 1.0e300);
        System.out.println(-0.0 + " " + (1 / -0.0 == -0.0 ? "-inf" : "?"));
    }
}
