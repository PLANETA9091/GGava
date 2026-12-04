public class Interfaces2 {
    interface Greeter {
        String greet(String who);
        default String greetTwice(String who) { return greet(who) + " " + greet(who); }
    }
    static class English implements Greeter {
        public String greet(String who) { return "Hello " + who; }
    }
    static class Loud implements Greeter {
        public String greet(String who) { return "HEY " + who.toUpperCase(); }
        public String greetTwice(String who) { return "[" + greet(who) + "]"; }
    }
    interface A { default String m() { return "A.m"; } }
    interface B { default String m() { return "B.m"; } }
    static class Both implements A, B {
        public String m() { return A.super.m() + "+" + B.super.m(); }
    }
    static int compare(Comparable<Integer> c, Integer o) { return c.compareTo(o); }
    public static void main(String[] args) {
        Greeter g = new English();
        System.out.println(g.greet("world"));
        System.out.println(g.greetTwice("world"));
        Greeter l = new Loud();
        System.out.println(l.greet("bob"));
        System.out.println(l.greetTwice("bob"));
        System.out.println(new Both().m());
        System.out.println(compare(5, 3));
        System.out.println(compare(5, 7));
        CharSequence cs = "charseq";
        System.out.println(cs.length() + ":" + cs.charAt(3) + ":" + cs);
        StringBuilder sb = new StringBuilder("sb");
        CharSequence cs2 = sb;
        System.out.println(cs2.length());
        Iterable<?> it = new java.util.ArrayList<String>();
        System.out.println(it != null);
        java.util.Iterator<String> itr = java.util.List.of("x").iterator();
        System.out.println(itr.hasNext());
        System.out.println(itr.next());
        System.out.println(itr.hasNext());
        java.util.List<String> lst = java.util.List.of("p", "q");
        System.out.println(lst);
        System.out.println(lst.size());
    }
}
