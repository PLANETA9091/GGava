import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

public class Collections25 {
    public static void main(String[] args) {
        List<String> names = new ArrayList<>();
        names.add("alice"); names.add("bob"); names.add("carol");
        names.add(1, "mid");
        System.out.println(names);
        System.out.println(names.get(2) + " " + names.size());
        names.remove("mid");
        names.set(0, "ALICE");
        System.out.println(names);

        for (String n : names) System.out.print(n.length() + " ");
        System.out.println();

        Map<String, Integer> ages = new HashMap<>();
        ages.put("alice", 30);
        ages.put("bob", 25);
        ages.put("carol", 41);
        System.out.println(ages.get("bob") + " " + ages.getOrDefault("dave", -1));
        System.out.println(ages.containsKey("carol") + " " + ages.size());
        ages.putIfAbsent("bob", 99);
        System.out.println(ages.get("bob"));
        ages.remove("carol");
        System.out.println(ages.size() + " " + ages.containsKey("carol"));

        int total = 0;
        for (Map.Entry<String, Integer> e : ages.entrySet()) {
            total += e.getValue();
        }
        System.out.println("total=" + total);

        List<Integer> nums = new ArrayList<>();
        for (int i = 10; i > 0; i--) nums.add(i * i);
        nums.sort(Integer::compareTo);
        System.out.println(nums);
        System.out.println(nums.contains(49) + " " + nums.indexOf(100));

        Map<String, List<String>> groups = new HashMap<>();
        groups.computeIfAbsent("mammals", k -> new ArrayList<>()).add("dog");
        groups.computeIfAbsent("mammals", k -> new ArrayList<>()).add("cat");
        System.out.println(groups.get("mammals"));
    }
}
