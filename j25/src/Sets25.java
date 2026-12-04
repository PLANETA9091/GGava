import java.util.HashSet;
import java.util.TreeSet;
import java.util.TreeMap;
import java.util.Set;

public class Sets25 {
    public static void main(String[] args) {
        Set<String> set = new HashSet<>();
        set.add("b"); set.add("a"); set.add("c"); set.add("a");
        System.out.println(set.size() + " " + set.contains("a") + " " + set.contains("z"));
        set.remove("b");
        System.out.println(set.size());
        int h = 0;
        for (String s : set) h += s.length();
        System.out.println("sum=" + h);

        TreeSet<Integer> ts = new TreeSet<>();
        ts.add(5); ts.add(1); ts.add(9); ts.add(3);
        System.out.println(ts.first() + " " + ts.last() + " " + ts.size());
        System.out.println(ts.contains(3) + " " + ts.contains(4));
        System.out.println(ts);

        TreeMap<String, Integer> tm = new TreeMap<>();
        tm.put("banana", 2); tm.put("apple", 1); tm.put("cherry", 3);
        System.out.println(tm.firstKey() + " " + tm.lastKey());
        System.out.println(tm.get("banana"));
        System.out.println(tm);
    }
}
