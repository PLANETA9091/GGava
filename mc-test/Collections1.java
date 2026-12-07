import java.util.*;

public class Collections1 {
    public static void main(String[] args) {
        List<String> list = new ArrayList<>();
        list.add("banana");
        list.add("apple");
        list.add("cherry");
        Collections.sort(list);
        System.out.println(list);

        Map<String, Integer> map = new HashMap<>();
        map.put("x", 10);
        map.put("y", 20);
        map.put("z", 30);
        int total = 0;
        for (Map.Entry<String, Integer> e : map.entrySet()) {
            total += e.getValue();
        }
        System.out.println(total);
        System.out.println(map.get("y"));
        System.out.println(map.getOrDefault("w", -1));

        Map<String, Integer> tree = new TreeMap<>();
        tree.put("delta", 4);
        tree.put("alpha", 1);
        tree.put("charlie", 3);
        System.out.println(tree.keySet());

        List<Integer> nums = new LinkedList<>();
        nums.add(5);
        nums.add(7);
        nums.add(9);
        int sum = 0;
        for (int n : nums) sum += n;
        System.out.println(sum);
        System.out.println(nums.removeFirst());

        Set<String> set = new LinkedHashSet<>();
        set.add("one");
        set.add("two");
        set.add("one");
        System.out.println(set.size());
        System.out.println(set.contains("two"));

        Deque<Integer> stack = new ArrayDeque<>();
        stack.push(1);
        stack.push(2);
        stack.push(3);
        System.out.println(stack.pop());
        System.out.println(stack.peek());

        List<String> copy = new ArrayList<>(list);
        copy.set(0, "apricot");
        System.out.println(copy.get(0) + "/" + list.get(0));
    }
}
