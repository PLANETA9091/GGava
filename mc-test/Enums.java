public class Enums {
    enum Color {
        RED, GREEN, BLUE
    }

    enum Planet {
        MERCURY(3.3e23), VENUS(4.9e24), EARTH(6.0e24);

        final double mass;
        Planet(double m) { mass = m; }
        double relativeToEarth() { return mass / 6.0e24; }
    }

    enum Op {
        ADD("+") { int apply(int a, int b) { return a + b; } },
        SUB("-") { int apply(int a, int b) { return a - b; } },
        MUL("*") { int apply(int a, int b) { return a * b; } };

        final String symbol;
        Op(String s) { symbol = s; }
        abstract int apply(int a, int b);
        String sym() { return symbol; }
    }

    public static void main(String[] args) {
        Color c = Color.GREEN;
        System.out.println(c.name());
        System.out.println(c.ordinal());
        System.out.println(Color.values().length);
        System.out.println(Color.valueOf("BLUE"));
        System.out.println(c == Color.GREEN);
        System.out.println(c.toString());

        int i = 0;
        for (Color col : Color.values()) {
            System.out.println(i + ":" + col.name() + "@" + col.ordinal());
            i++;
        }

        switch (c) {
            case RED: System.out.println("red branch"); break;
            case GREEN: System.out.println("green branch"); break;
            case BLUE: System.out.println("blue branch"); break;
        }

        // switch expression
        int order = switch (c) {
            case RED -> 1;
            case GREEN -> 2;
            case BLUE -> 3;
        };
        System.out.println(order);

        System.out.println(Planet.EARTH.relativeToEarth() > Planet.MERCURY.relativeToEarth());

        for (Op o : Op.values()) {
            System.out.println(o.sym() + "=" + o.apply(6, 2));
        }

        System.out.println(Op.valueOf("SUB").sym());
        try {
            Color.valueOf("PURPLE");
        } catch (IllegalArgumentException e) {
            System.out.println("no purple");
        }

        // enum compareTo
        System.out.println(Color.RED.compareTo(Color.BLUE));
        System.out.println(Color.BLUE.compareTo(Color.RED));
        System.out.println(Color.RED.equals(Color.RED));

        // enums in sets/maps
        java.util.EnumSet<Color> set = java.util.EnumSet.of(Color.RED, Color.BLUE);
        System.out.println(set.size());
        java.util.EnumMap<Color, String> map = new java.util.EnumMap<>(Color.class);
        map.put(Color.GREEN, "go");
        System.out.println(map.get(Color.GREEN));
    }
}
