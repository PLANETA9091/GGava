import java.util.*;

public class Generics1 {
    static class Box<T> {
        T value;
        Box(T v) { value = v; }
        T get() { return value; }
        void set(T v) { value = v; }
        <R> R map(java.util.function.Function<T, R> f) { return f.apply(value); }
    }

    static <T extends Comparable<T>> T maxOf(List<T> items) {
        T best = items.get(0);
        for (T t : items) {
            if (t.compareTo(best) > 0) best = t;
        }
        return best;
    }

    static <K, V> Map<V, K> invert(Map<K, V> src) {
        Map<V, K> out = new HashMap<>();
        for (Map.Entry<K, V> e : src.entrySet()) {
            out.put(e.getValue(), e.getKey());
        }
        return out;
    }

    interface Producer<T> { T produce(); }

    static class StringProducer implements Producer<String> {
        public String produce() { return "made"; }
    }

    public static void main(String[] args) {
        Box<String> bs = new Box<>("hello");
        System.out.println(bs.get());
        bs.set("world");
        System.out.println(bs.get());
        System.out.println(bs.map(String::length));

        Box<Integer> bi = new Box<>(7);
        System.out.println(bi.get() * 2);

        List<Integer> nums = List.of(5, 2, 9, 1);
        System.out.println(maxOf(nums));

        List<String> words = List.of("pear", "zoo", "ant");
        System.out.println(maxOf(words));

        Map<String, Integer> m = new LinkedHashMap<>();
        m.put("a", 1);
        m.put("b", 2);
        Map<Integer, String> inv = invert(m);
        System.out.println(inv.get(2));

        Producer<String> p = new StringProducer();
        System.out.println(p.produce());

        // raw types still work
        Box raw = new Box(3);
        Object o = raw.get();
        System.out.println(o instanceof Integer);
        System.out.println(((Integer) o) + 1);

        // generic method on wildcard list
        List<Number> numsN = List.of(1, 2.5);
        double t = 0;
        for (Number n : numsN) {
            t += n.doubleValue();
        }
        System.out.println(t);

        // nested generics
        Map<String, List<Integer>> groups = new HashMap<>();
        groups.put("odd", List.of(1, 3, 5));
        groups.put("even", List.of(2, 4));
        System.out.println(groups.get("odd").size() + groups.get("even").size());

        // Comparable sorting with generic list
        List<Integer> sorted = new ArrayList<>(List.of(5, 2, 9, 1));
        Collections.sort(sorted, Comparator.naturalOrder());
        System.out.println(sorted);
    }
}
