import java.util.HashMap;
public class HashMaps {
    public static void main(String[] args) {
        HashMap<String, Integer> ages = new HashMap<>();
        System.out.println(ages.size());
        System.out.println(ages.isEmpty());
        ages.put("alice", 30);
        ages.put("bob", 25);
        ages.put("carol", 28);
        System.out.println(ages.size());
        System.out.println(ages.get("alice"));
        System.out.println(ages.get("nobody"));
        System.out.println(ages.getOrDefault("nobody", -1));
        System.out.println(ages.getOrDefault("bob", -1));
        System.out.println(ages.containsKey("carol"));
        System.out.println(ages.containsKey("dave"));
        Integer old = ages.put("alice", 31);
        System.out.println(old);
        System.out.println(ages.get("alice"));
        System.out.println(ages.remove("carol"));
        System.out.println(ages.remove("carol"));
        System.out.println(ages.size());
        System.out.println(ages.containsValue(25));
        System.out.println(ages.containsValue(99));
        System.out.println(ages);
        ages.put(null, 0);
        System.out.println(ages.get(null));
        HashMap<Integer, String> squares = new HashMap<>();
        for (int i = 1; i <= 5; i++) squares.put(i * i, "s" + i);
        System.out.println(squares.get(9));
        System.out.println(squares.get(4));
        System.out.println(squares.size());
        HashMap<String, String> d = new HashMap<>();
        d.put("k", "v");
        String prev = d.put("k", "v2");
        System.out.println(prev + "->" + d.get("k"));
        HashMap<Integer, Integer> m2 = new HashMap<>();
        for (int i = 0; i < 50; i++) m2.put(i, i * 2);
        int sum = 0;
        for (int i = 0; i < 50; i++) sum += m2.get(i);
        System.out.println(sum);
        m2.remove(25);
        System.out.println(m2.size());
        System.out.println(m2.get(25));
    }
}
