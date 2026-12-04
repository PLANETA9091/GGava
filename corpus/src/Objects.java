public class Objects {
    static class Animal {
        String name;
        Animal(String n) { name = n; }
        String speak() { return name + " makes a sound"; }
        String speakLoud() { return speak().toUpperCase(); }
        public String toString() { return "Animal(" + name + ")"; }
        public boolean equals(Object o) {
            if (!(o instanceof Animal)) return false;
            return ((Animal) o).name.equals(this.name);
        }
        public int hashCode() { return name.hashCode() * 7; }
    }
    static class Dog extends Animal {
        Dog(String n) { super(n); }
        String speak() { return name + " barks"; }
    }
    static class Cat extends Animal {
        Cat(String n) { super(n); }
        String speak() { return name + " meows"; }
    }
    interface Pet { String petName(); }
    static class Puppy extends Dog implements Pet {
        Puppy(String n) { super(n); }
        public String petName() { return "pet:" + name; }
    }
    static abstract class Shape {
        abstract double area();
        String describe() { return "area=" + area(); }
    }
    static class Circle extends Shape {
        double r;
        Circle(double r) { this.r = r; }
        double area() { return 3.0 * r * r; }
    }
    static int counter = 0;
    static { counter += 10; System.out.println("static-init Animals"); }
    public static void main(String[] args) {
        Animal a = new Animal("generic");
        Dog d = new Dog("Rex");
        Cat c = new Cat("Tom");
        System.out.println(a.speak());
        System.out.println(d.speak());
        System.out.println(c.speak());
        System.out.println(d.speakLoud());
        Animal[] zoo = { a, d, c };
        for (Animal z : zoo) System.out.println(z.speak());
        for (Animal z : zoo) System.out.println(z);
        System.out.println(a.equals(new Animal("generic")));
        System.out.println(a.equals(d));
        System.out.println(d.equals(d));
        System.out.println(a.hashCode() == new Animal("generic").hashCode());
        Pet p = new Puppy("Bit");
        System.out.println(p.petName());
        System.out.println(((Dog) p).speak());
        System.out.println(p instanceof Animal);
        System.out.println(p instanceof Pet);
        Animal pa = (Animal) p;
        System.out.println(pa instanceof Cat);
        Shape s = new Circle(2);
        System.out.println(s.describe());
        System.out.println(s instanceof Shape);
        System.out.println(counter);
        Object o = "str";
        String str = (String) o;
        System.out.println(str.length());
        System.out.println(d.name);
    }
}
