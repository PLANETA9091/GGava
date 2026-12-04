public class Features25 {
    sealed interface Shape permits Circle, Rect {}
    record Circle(double r) implements Shape {}
    record Rect(double w, double h) implements Shape {}

    record Point(int x, int y) {
        Point plus(Point o) { return new Point(x + o.x, y + o.y); }
    }

    static String area(Shape s) {
        return switch (s) {
            case Circle c -> "circle " + (3.14159 * c.r() * c.r());
            case Rect(double w, double h) when w == h -> "square " + (w * h);
            case Rect r -> "rect " + (r.w() * r.h());
        };
    }

    public static void main(String[] args) {
        Point a = new Point(2, 3);
        Point b = new Point(10, 20);
        System.out.println(a.plus(b));

        for (Shape s : new Shape[]{ new Circle(1), new Rect(3, 4), new Rect(5, 5) }) {
            System.out.println(area(s));
        }

        Object o = "hello";
        if (o instanceof String s && s.length() > 3) {
            System.out.println("str: " + s.toUpperCase());
        }

        String block = """
            line1
            line2""";
        System.out.println("block[" + block.length() + "]");
        System.out.println(block);

        var nums = new int[]{5, 2, 8, 1};
        java.util.Arrays.sort(nums);
        System.out.println(java.util.Arrays.toString(nums));

        String joined = String.join("-", "a", "b", "c");
        System.out.println(joined);
        System.out.println("abc".repeat(3));
        System.out.println("  pad  ".trim() + "|");
        System.out.println("a,b,,c".split(",").length);
    }
}
