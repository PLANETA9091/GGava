import java.util.List;
import java.util.ArrayList;
import java.util.stream.Collectors;
import java.util.stream.Stream;
import java.util.Map;
import java.util.HashMap;

public class Streams25 {
    public static void main(String[] args) {
        List<String> names = new ArrayList<>();
        names.add("alice"); names.add("bob"); names.add("carol"); names.add("dave");

        List<String> upper = names.stream()
            .filter(s -> s.length() > 3)
            .map(String::toUpperCase)
            .collect(Collectors.toList());
        System.out.println(upper);

        long count = names.stream().filter(s -> s.startsWith("c")).count();
        System.out.println(count);

        int letters = names.stream().mapToInt(String::length).sum();
        System.out.println(letters);

        List<Integer> nums = new ArrayList<>();
        for (int i = 1; i <= 10; i++) nums.add(i);
        int sumSq = nums.stream().filter(n -> n % 2 == 0).mapToInt(n -> n * n).sum();
        System.out.println(sumSq);

        Map<Integer, String> byLen = names.stream()
            .collect(Collectors.toMap(String::length, s -> s, (a, b) -> a + "/" + b));
        System.out.println(byLen.get(5));

        String joined = names.stream().collect(Collectors.joining(", ", "[", "]"));
        System.out.println(joined);

        List<Integer> sorted = nums.stream().sorted((a, b) -> b - a).limit(3).collect(Collectors.toList());
        System.out.println(sorted);

        boolean any = names.stream().anyMatch(s -> s.contains("li"));
        System.out.println(any);

        System.out.println(Stream.of("x", "y", "z").collect(Collectors.toList()));
    }
}
