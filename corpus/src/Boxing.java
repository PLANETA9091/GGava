public class Boxing {
    public static void main(String[] a) {
        Integer i = 127;
        Integer j = 127;
        System.out.println(i == j);
        Integer k = 128;
        Integer l = 128;
        System.out.println(k == l);
        System.out.println(k.equals(l));
        Integer m = -128;
        System.out.println(m == -128 + 0);
        int x = k;
        System.out.println(x);
        long lv = k;
        System.out.println(lv);
        double dv = k;
        System.out.println(dv);
        Integer parsed = Integer.valueOf("123");
        System.out.println(parsed);
        System.out.println(Integer.parseInt("456") + 1);
        System.out.println(Integer.parseInt("-42"));
        System.out.println(Integer.parseInt("ff", 16));
        System.out.println(Integer.parseInt("777", 8));
        try { Integer.parseInt("12x"); } catch (NumberFormatException e) { System.out.println("nfe1"); }
        try { Integer.parseInt(""); } catch (NumberFormatException e) { System.out.println("nfe2"); }
        try { Integer.parseInt("-"); } catch (NumberFormatException e) { System.out.println("nfe3"); }
        try { Integer.parseInt("2147483648"); } catch (NumberFormatException e) { System.out.println("nfe4"); }
        try { Integer.parseInt(" 12"); } catch (NumberFormatException e) { System.out.println("nfe5"); }
        System.out.println(Integer.toString(255, 16));
        System.out.println(Integer.toString(-255, 2));
        System.out.println(Integer.toHexString(255));
        System.out.println(Integer.toBinaryString(10));
        System.out.println(Integer.toOctalString(64));
        System.out.println(Integer.MAX_VALUE + " " + Integer.MIN_VALUE);
        System.out.println(Integer.compare(1, 2));
        System.out.println(Integer.compare(2, 1));
        System.out.println(Integer.compare(1, 1));
        System.out.println(Integer.max(3, 9) + Integer.min(3, 9));
        System.out.println(Integer.bitCount(255));
        Long big = 9999999999L;
        System.out.println(big);
        System.out.println(Long.parseLong("9876543210"));
        System.out.println(Long.MAX_VALUE);
        System.out.println(Long.MIN_VALUE);
        System.out.println(big.intValue());
        Double d = 2.5;
        System.out.println(d);
        System.out.println(d.intValue());
        System.out.println(Double.parseDouble("1.5e2"));
        System.out.println(Double.parseDouble("1."));
        System.out.println(Double.parseDouble(".5"));
        try { Double.parseDouble("1z"); } catch (NumberFormatException e) { System.out.println("nfe6"); }
        System.out.println(Double.compare(1.0, 2.0));
        System.out.println(Double.compare(2.0, 1.0));
        System.out.println(Double.compare(1.0, 1.0));
        System.out.println(Double.isNaN(0.0 / 0.0));
        System.out.println(Double.isInfinite(1.0 / 0.0));
        Boolean b = true;
        System.out.println(b);
        System.out.println(!b);
        Character ch = 'A';
        System.out.println(ch);
        System.out.println(Character.isDigit('9'));
        System.out.println(Character.isDigit('a'));
        System.out.println(Character.isLetter('a'));
        System.out.println(Character.isWhitespace(' '));
        System.out.println(Character.toUpperCase('q'));
        System.out.println(Character.getNumericValue('7'));
        Short sh = 300;
        System.out.println(sh);
        Byte by = 100;
        System.out.println(by);
        Object[] mixed = {i, b, ch, d};
        for (Object o : mixed) System.out.println(o.getClass().getName() + "=" + o);
        int sum = 0;
        for (Integer e : new Integer[]{1, 2, 3}) sum += e;
        System.out.println(sum);
        System.out.println(Integer.valueOf(5) instanceof Object);
    }
}
