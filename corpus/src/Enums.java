public class Enums {
    enum Color {
        RED, GREEN, BLUE;
    }
    enum Planet {
        MERCURY(3.303e+23, 2.4397e6),
        VENUS(4.869e+24, 6.0518e6);
        private final double mass;
        private final double radius;
        Planet(double mass, double radius) {
            this.mass = mass;
            this.radius = radius;
        }
        double surfaceGravity() { return 6.67300E-11 * mass / (radius * radius); }
        String tag() { return name() + "@" + ordinal(); }
    }
    public static void main(String[] args) {
        Color c = Color.GREEN;
        System.out.println(c);
        System.out.println(c.name());
        System.out.println(c.ordinal());
        System.out.println(Color.values().length);
        for (Color col : Color.values()) System.out.print(col + " ");
        System.out.println();
        System.out.println(Color.valueOf("BLUE"));
        try { Color.valueOf("PURPLE"); } catch (IllegalArgumentException e) { System.out.println("enum nfe"); }
        System.out.println(c == Color.GREEN);
        System.out.println(c.equals(Color.RED));
        System.out.println(c.compareTo(Color.RED));
        System.out.println(Color.RED.compareTo(Color.BLUE));
        System.out.println(c.hashCode() != 0);
        System.out.println(Planet.VENUS.surfaceGravity() > Planet.MERCURY.surfaceGravity());
        System.out.println(Planet.MERCURY.tag());
        switch (c) {
            case RED: System.out.println("r"); break;
            case GREEN: System.out.println("g"); break;
            case BLUE: System.out.println("b"); break;
        }
    }
}
