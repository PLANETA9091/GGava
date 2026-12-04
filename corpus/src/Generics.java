import java.util.ArrayList;
public class Generics {
    static class Box<T extends Comparable<T>> implements Comparable<Box<T>> {
        T v;
        Box(T v) { this.v = v; }
        public int compareTo(Box<T> o) { return v.compareTo(o.v); }
        public String toString() { return "Box(" + v + ")"; }
    }
    static <T> T first(ArrayList<T> list) { return list.get(0); }
    static <T extends Number> double sum(ArrayList<T> nums) {
        double t = 0;
        for (T n : nums) t += n.doubleValue();
        return t;
    }
    public static void main(String[] args) {
        ArrayList<String> names = new ArrayList<>();
        names.add("carol");
        names.add("alice");
        names.add("bob");
        System.out.println(names);
        System.out.println(names.size());
        System.out.println(names.get(1));
        names.set(1, "ALICE");
        System.out.println(names);
        System.out.println(names.contains("bob"));
        System.out.println(names.contains("zed"));
        System.out.println(names.indexOf("carol"));
        names.remove(0);
        System.out.println(names);
        names.remove("bob");
        System.out.println(names + " " + names.isEmpty());
        names.clear();
        System.out.println(names.isEmpty());
        for (int i = 0; i < 20; i++) names.add("n" + i);
        System.out.println(names.size());
        System.out.println(names.get(19));
        int total = 0;
        for (String n : names) total += n.length();
        System.out.println(total);
        java.util.Collections.sort(names);
        System.out.println(names.get(0) + ".." + names.get(19));
        ArrayList<Integer> nums = new ArrayList<>();
        for (int i = 5; i >= 1; i--) nums.add(i * 11);
        System.out.println(sum(nums));
        java.util.Collections.sort(nums);
        System.out.println(nums);
        ArrayList<Box<String>> boxes = new ArrayList<>();
        boxes.add(new Box<>("pear"));
        boxes.add(new Box<>("apple"));
        System.out.println(boxes);
        System.out.println(first(boxes));
        System.out.println(boxes.get(0).compareTo(boxes.get(1)));
        java.util.Collections.sort(boxes);
        System.out.println(boxes);
        ArrayList<Object> any = new ArrayList<>();
        any.add(null);
        System.out.println(any + " " + any.size());
        any.remove(0);
        System.out.println(any);
    }
}
