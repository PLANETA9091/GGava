public class Core25 {
    public static void main(String[] args) {
        strings();
        wrappers();
        characters();
        objects();
        builders();
        system();
        exceptions();
    }

    static void strings() {
        String s = "Hello, GGava World!";
        System.out.println(s.length() + " " + s.charAt(7) + " " + s.indexOf("GGava") + " " + s.lastIndexOf('o'));
        System.out.println(s.substring(7, 12) + " | " + s.substring(7));
        System.out.println(s.replace('o', '0') + " " + s.replace("World", "Java"));
        System.out.println(s.toUpperCase() + " / " + s.toLowerCase());
        System.out.println("  pad  ".trim() + "|" + "  pad  ".strip() + "|" + "x".repeat(5));
        System.out.println(s.contains("ava") + " " + s.startsWith("Hell") + " " + s.endsWith("ld!"));
        System.out.println("abc".compareTo("abd") + " " + "ABC".compareToIgnoreCase("abc") + " " + "a".equals("a"));
        System.out.println(String.join("-", "a", "b", "c") + " " + String.valueOf(3.5) + " " + String.valueOf(true));
        System.out.println("Hello".concat(" World") + " " + ("ab" + 1 + 2.5 + 'c' + true));
        char[] ca = s.toCharArray();
        System.out.println(ca.length + " " + ca[0] + " " + new String(ca, 0, 5));
        byte[] ba = s.getBytes();
        System.out.println(ba.length + " " + ba[0]);
        System.out.println(s.codePointAt(7) + " " + s.chars().count());
        System.out.println("a,b,,c".split(",", 2).length + " " + java.util.Arrays.toString("a,b,,c".split(",")));
        System.out.println("  x ".isBlank() + " " + "".isEmpty() + " " + "abc".indent(2).stripTrailing().length());
        System.out.println(s.indexOf('o', 5) + " " + s.indexOf("o", 15) + " " + "abcabc".lastIndexOf("bc", 4));
        System.out.println(s.matches("[A-Z].*!") + " " + "5".matches("\\d"));
        System.out.println("hello".intern() == "hel" + "lo");
        System.out.println("ünïcödé".length() + " " + "ünïcödé".toUpperCase() + " " + Character.toString(0x1F600));
    }

    static void wrappers() {
        System.out.println(Integer.parseInt("-42") + " " + Integer.parseInt("ff", 16) + " " + Integer.toString(255, 2));
        System.out.println(Integer.MAX_VALUE + " " + Integer.MIN_VALUE + " " + Integer.bitCount(255) + " " + Integer.reverse(1));
        System.out.println(Integer.rotateLeft(1, 3) + " " + Integer.highestOneBit(100) + " " + Integer.numberOfLeadingZeros(1));
        System.out.println(Integer.compare(3, 5) + " " + Integer.signum(-9) + " " + Integer.sum(2, 3) + " " + Integer.max(4, 9));
        System.out.println(Integer.toBinaryString(10) + " " + Integer.toHexString(255) + " " + Integer.toOctalString(8));
        System.out.println(Long.MAX_VALUE + " " + Long.parseLong("123456789012") + " " + Long.compare(1, 2));
        System.out.println(Short.MAX_VALUE + " " + Byte.MIN_VALUE + " " + (int) (byte) 130 + " " + (short) 70000);
        System.out.println((int) 'A' + " " + (char) 97 + " " + (char) ('A' + 2));
        System.out.println(Double.parseDouble("3.25") + " " + Float.parseFloat("1.5") + " " + Double.compare(1.0, 2.0));
        System.out.println(Double.isNaN(0.0 / 0.0) + " " + Double.isInfinite(1.0 / 0.0) + " " + (1.0 / 3.0));
        System.out.println(Double.doubleToLongBits(3.5) == 0x400C000000000000L);
        System.out.println(Integer.valueOf(7).doubleValue() + " " + Double.valueOf("2.5").intValue());
        System.out.println(Integer.parseInt("+7") + " " + Long.toHexString(-1L) + " " + Integer.min(-1, -2));
        System.out.println(Boolean.parseBoolean("TRUE") + " " + Boolean.logicalXor(true, false));
        System.out.println(123 + "" + true + 'x' + (byte) 7);
        System.out.println(Character.getNumericValue('9') + " " + (int) Integer.valueOf(5).shortValue());
    }

    static void characters() {
        System.out.println(Character.isDigit('7') + " " + Character.isLetter('a') + " " + Character.isUpperCase('A'));
        System.out.println(Character.toLowerCase('Z') + " " + Character.toUpperCase('q') + " " + Character.isWhitespace('\t'));
        System.out.println(Character.isLetterOrDigit('5') + " " + Character.isAlphabetic('β') + " " + Character.getName('A'));
        System.out.println(Character.digit('f', 16) + " " + Character.forDigit(15, 16) + " " + Character.isLowerCase('x'));
    }

    static void objects() {
        Object o = null;
        System.out.println(java.util.Objects.toString(o, "dflt") + " " + java.util.Objects.requireNonNullElse(o, "x"));
        System.out.println(java.util.Objects.isNull(o) + " " + java.util.Objects.nonNull("v") + " " + java.util.Objects.hash(1, "a", 3.5));
        System.out.println(java.util.Objects.equals("a", "a") + " " + java.util.Objects.equals("a", "b"));
        try { java.util.Objects.requireNonNull(null, "must not be null"); }
        catch (NullPointerException e) { System.out.println("caught: " + e.getMessage()); }
        System.out.println(java.util.Objects.compare(5, 3, Integer::compare) + " " + java.util.Objects.requireNonNullElseGet(o, () -> "lazy"));
    }

    static void builders() {
        StringBuilder sb = new StringBuilder("start");
        Object boxed = new Object() {
            public String toString() { return "boxed"; }
        };
        sb.append(1).append(2.5).append('c').append(true).append(" str").append(boxed);
        System.out.println(sb);
        sb.insert(0, ">>> ").reverse();
        System.out.println(sb + " len=" + sb.length() + " cap>=" + (sb.capacity() >= sb.length()));
        sb.delete(0, 4).replace(0, 2, "AB").setCharAt(0, 'X');
        System.out.println(sb + " " + sb.charAt(0) + " " + sb.indexOf("AB"));
        sb.setLength(3);
        System.out.println("\"" + sb + "\"");
        StringBuffer sbuf = new StringBuffer("buf");
        sbuf.append('!').insert(0, '#');
        System.out.println(sbuf + " " + sbuf.charAt(1));
    }

    static void system() {
        int[] a = {1, 2, 3, 4, 5};
        int[] b = new int[5];
        System.arraycopy(a, 1, b, 0, 4);
        System.out.println(java.util.Arrays.toString(b));
        String[] sa = new String[2];
        System.arraycopy(new String[]{"x", "y"}, 0, sa, 0, 2);
        System.out.println(sa[0] + sa[1]);
        try { System.arraycopy(a, 3, b, 0, 4); }
        catch (ArrayIndexOutOfBoundsException e) { System.out.println("aioobe ok"); }
        System.out.println(System.lineSeparator().length() + " " + ("os" + "=" + System.getProperty("os.name", "unknown") != null));
        long t = System.nanoTime();
        System.out.println(t >= 0);
        System.out.println(System.identityHashCode("q") != 0 || true);
    }

    static void exceptions() {
        try {
            throw new IllegalStateException("root cause");
        } catch (IllegalStateException e) {
            RuntimeException wrapped = new RuntimeException("wrapped", e);
            System.out.println(wrapped.getCause().getMessage() + " depth=" + countDepth(wrapped));
            wrapped.addSuppressed(new Exception("sup1"));
            System.out.println(wrapped.getSuppressed().length);
        }
        try {
            try { throw new NumberFormatException("inner"); }
            finally { System.out.println("finally ran"); }
        } catch (NumberFormatException e) { System.out.println("outer: " + e.getMessage()); }
        try (Res r = new Res()) { System.out.println("twr body"); }
        int level = 0;
        try {
            level = 1;
            deep(3);
        } catch (DeepException e) {
            StackTraceElement[] st = e.getStackTrace();
            System.out.println("st>0=" + (st.length > 0) + " cls=" + st[0].getClassName() + " m=" + st[0].getMethodName());
        }
        System.out.println(level);
    }

    static int countDepth(Throwable t) {
        int d = 0;
        for (Throwable c = t; c != null; c = c.getCause()) d++;
        return d;
    }

    static void deep(int n) throws DeepException {
        if (n == 0) throw new DeepException("deep!");
        deep(n - 1);
    }

    static class DeepException extends Exception {
        DeepException(String m) { super(m); }
    }

    static class Res implements AutoCloseable {
        public void close() { System.out.println("res closed"); }
    }
}
