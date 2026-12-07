public class Records {
    record Point(int x, int y) {}
    record Person(String name, int age, Point home) {}
    record Empty() {}

    public static void main(String[] args) {
        Point p = new Point(3, 4);
        System.out.println(p.x());
        System.out.println(p.y());
        System.out.println(p);

        Point q = new Point(3, 4);
        Point r = new Point(4, 3);
        System.out.println(p.equals(q));
        System.out.println(p.equals(r));
        System.out.println(p.equals(null));
        System.out.println(p.hashCode() == q.hashCode());

        Person person = new Person("Ada", 36, p);
        System.out.println(person.name());
        System.out.println(person.age());
        System.out.println(person.home());
        System.out.println(person);

        Empty e1 = new Empty();
        Empty e2 = new Empty();
        System.out.println(e1.equals(e2));
        System.out.println(e1);

        // record in a collection
        java.util.List<Point> pts = new java.util.ArrayList<>();
        pts.add(p);
        pts.add(q);
        pts.add(r);
        System.out.println(pts.contains(new Point(4, 3)));
        System.out.println(pts.size());

        // instanceof pattern
        Object o = person;
        if (o instanceof Person pp) {
            System.out.println(pp.name());
        }

        // record destructure via pattern
        if (o instanceof Person(String nm, int age, Point home)) {
            System.out.println(nm + "@" + age);
            System.out.println(home.x());
        }
    }
}
