public class Strings {
    public static void main(String[] args) {
        String s = "Hello, GGava World!";
        System.out.println(s.length());
        System.out.println(s.charAt(4));
        System.out.println(s.substring(7));
        System.out.println(s.substring(7, 12));
        System.out.println(s.indexOf("GGava"));
        System.out.println(s.indexOf('o'));
        System.out.println(s.lastIndexOf('o'));
        System.out.println(s.toUpperCase());
        System.out.println(s.toLowerCase());
        System.out.println(s.replace("GGava", "Rust"));
        System.out.println(s.equals("Hello, GGava World!"));
        System.out.println(s.equals("other"));
        System.out.println(s.equalsIgnoreCase("hello, ggava world!"));
        System.out.println(s.compareTo("Hello, GGava World!") == 0);
        System.out.println(s.compareTo("Zebra") < 0);
        System.out.println(s.startsWith("Hello"));
        System.out.println(s.endsWith("World!"));
        System.out.println(s.contains("ava"));
        System.out.println(s.isEmpty());
        System.out.println("".isEmpty());
        System.out.println(s.trim());
        System.out.println(s.strip());

        StringBuilder sb = new StringBuilder();
        sb.append("count:");
        for (int i = 1; i <= 3; i++) {
            sb.append(' ').append(i);
        }
        sb.insert(0, "[");
        sb.append("]");
        System.out.println(sb.toString());
        System.out.println(sb.length());
        sb.reverse();
        System.out.println(sb.toString());

        String built = "";
        for (int i = 0; i < 5; i++) {
            built += i;
        }
        System.out.println(built);

        // concat via + with mixed types
        int x = 42;
        long l = 123456789012345L;
        double d = 2.5;
        boolean b = true;
        char c = 'Z';
        System.out.println("mix: " + x + " " + l + " " + d + " " + b + " " + c);

        // char array roundtrip
        char[] chars = s.toCharArray();
        System.out.println(chars.length);
        System.out.println(chars[0]);
        String rebuilt = new String(chars);
        System.out.println(rebuilt.equals(s));

        // String.valueOf
        System.out.println(String.valueOf(123));
        System.out.println(String.valueOf(4.5));
        System.out.println(String.valueOf(true));
        System.out.println(String.valueOf(new char[]{'a', 'b', 'c'}));

        // split literal
        String csv = "a,b,c";
        String[] parts = csv.split(",");
        System.out.println(parts.length);
        System.out.println(parts[1]);

        // string comparisons
        System.out.println("abc".compareTo("abd"));
        System.out.println("abc".compareTo("abc"));
        System.out.println("b".compareTo("a"));

        // substring edge cases
        String t = "abcdef";
        System.out.println(t.substring(0, 6));
        System.out.println(t.substring(3, 3).isEmpty());

        // repeat and join
        System.out.println("ab".repeat(3));
        System.out.println(String.join("-", "x", "y", "z"));

        // chars
        int letters = 0;
        for (char ch : s.toCharArray()) {
            if (Character.isLetter(ch)) letters++;
        }
        System.out.println(letters);
        System.out.println(Character.toUpperCase('q'));
        System.out.println(Character.isDigit('7'));
    }
}
