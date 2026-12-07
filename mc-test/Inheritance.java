public class Inheritance {
    interface Shape {
        double area();
        default String describe() {
            return "shape with area " + area();
        }
        static Shape unit() {
            return new Square(1);
        }
    }

    static abstract class Base implements Shape {
        String name;
        Base(String name) { this.name = name; }
        public String getName() { return name; }
        abstract double perimeter();
    }

    static class Square extends Base {
        double side;
        Square(double s) {
            super("square");
            this.side = s;
        }
        public double area() { return side * side; }
        double perimeter() { return 4 * side; }
        public String describe() {
            return super.describe() + " (square)";
        }
    }

    static class Circle extends Base {
        double r;
        Circle(double r) {
            super("circle");
            this.r = r;
        }
        public double area() { return 3.0 * r * r; }
        double perimeter() { return 6.0 * r; }
    }

    static class Animal {
        void speak() { System.out.println("..."); }
    }

    static class Dog extends Animal {
        @Override
        void speak() { System.out.println("woof"); }
        void fetch() { System.out.println("fetching"); }
    }

    public static void main(String[] args) {
        Shape sq = new Square(3);
        System.out.println(sq.area());
        System.out.println(sq.describe());

        Shape ci = new Circle(2);
        System.out.println(ci.area());
        System.out.println(ci.describe());

        Shape unit = Shape.unit();
        System.out.println(unit.area());

        Base b = new Square(2);
        System.out.println(b.getName());
        System.out.println(((Square) b).perimeter());

        Animal a = new Dog();
        a.speak();
        if (a instanceof Dog) {
            Dog d = (Dog) a;
            d.fetch();
        }
        System.out.println(a instanceof Animal);
        try { String bad = (String) (Object) a; System.out.println(bad); } catch (ClassCastException e) { System.out.println("not a string"); }

        // polymorphic dispatch through array
        Base[] shapes = { new Square(1), new Circle(1) };
        double total = 0;
        for (Base s : shapes) {
            total += s.area();
        }
        System.out.println(total);

        // object identity + equals defaults
        Square s1 = new Square(5);
        Square s2 = s1;
        System.out.println(s1 == s2);
        System.out.println(s1.equals(s2));
        System.out.println(s1.equals(new Square(5)));

        // toString default
        System.out.println(s1.getClass().getName());

        // hierarchical constructors
        System.out.println(new Circle(0).getName());
    }
}
