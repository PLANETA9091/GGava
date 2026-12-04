public class Strings {
    public static void main(String[] a) {
        String s = "Hello, World";
        System.out.println(s.length());
        System.out.println(s.charAt(4));
        System.out.println(s.substring(7));
        System.out.println(s.substring(0, 5));
        System.out.println(s.indexOf('o'));
        System.out.println(s.indexOf("World"));
        System.out.println(s.lastIndexOf('o'));
        System.out.println(s.indexOf('z'));
        System.out.println(s.toUpperCase());
        System.out.println(s.toLowerCase());
        System.out.println("  pad  ".trim());
        System.out.println("  pad  ".strip());
        System.out.println(s.replace('o', '0'));
        System.out.println(s.replace("World", "GGava"));
        System.out.println(s.startsWith("Hello"));
        System.out.println(s.endsWith("World"));
        System.out.println(s.contains("lo, W"));
        System.out.println(s.equals("Hello, World"));
        System.out.println(s.equals("hello, world"));
        System.out.println(s.equalsIgnoreCase("HELLO, WORLD"));
        System.out.println(s.compareTo("Hello"));
        System.out.println("abc".compareTo("abd"));
        System.out.println(s.hashCode());
        System.out.println("x".hashCode());
        System.out.println("".hashCode());
        System.out.println(s.isEmpty());
        System.out.println("".isEmpty());
        System.out.println(s.concat("!"));
        System.out.println("ab".repeat(3));
        System.out.println(String.valueOf(123));
        System.out.println(String.valueOf(1.5));
        System.out.println(String.valueOf(true));
        System.out.println(String.valueOf('c'));
        System.out.println("a" + "b" + 1 + 2.0);
        // String.format: documented gap in first slice
        char[] cs = s.toCharArray();
        System.out.println(cs.length + ":" + cs[0] + cs[11]);
        StringBuilder sb = new StringBuilder();
        sb.append("x").append(1).append('-').append(2L).append(true).append(3.5);
        System.out.println(sb.toString());
        System.out.println(sb.length());
        sb.reverse();
        System.out.println(sb.toString());
        StringBuilder sb2 = new StringBuilder("abc");
        sb2.insert(1, "Z");
        sb2.deleteCharAt(0);
        sb2.setCharAt(0, 'Q');
        System.out.println(sb2.toString());
        System.out.println(sb2.indexOf("QZ"));
        System.out.println("abc".charAt(1));
        try { "abc".charAt(5); } catch (StringIndexOutOfBoundsException e) { System.out.println("sioobe:" + e.getMessage()); }
        try { "abc".substring(1, 5); } catch (StringIndexOutOfBoundsException e) { System.out.println("sub"); }
        System.out.println("a,b,,c".split(",", -1).length);
        System.out.println("a,b,,c".split(",")[0] + "|" + "a,b,,c".split(",")[1]);
        String big = "";
        for (int i = 0; i < 100; i++) big += i % 10;
        System.out.println(big.length());
        System.out.println(big.charAt(97));
    }
}
