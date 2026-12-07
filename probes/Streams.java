import java.util.*;
import java.util.stream.*;
import java.util.function.*;

public class Streams {
    public static void main(String[] args) {
        List<Integer> nums = List.of(1, 2, 3, 4, 5, 6, 7, 8, 9, 10);

        List<Integer> evens = nums.stream().filter(n -> n % 2 == 0).collect(Collectors.toList());
        System.out.println(evens);

        int sum = nums.stream().mapToInt(n -> n).sum();
        System.out.println(sum);

        List<String> labels = nums.stream().limit(3).map(n -> "n" + n).collect(Collectors.toList());
        System.out.println(labels);

        Optional<Integer> max = nums.stream().max(Integer::compareTo);
        System.out.println(max.orElse(-1));

        long count = nums.stream().filter(n -> n > 100).count();
        System.out.println(count);

        int reduced = nums.stream().reduce(0, Integer::sum);
        System.out.println(reduced);

        Map<Boolean, List<Integer>> parts = nums.stream().collect(Collectors.partitioningBy(n -> n % 2 == 0));
        System.out.println(parts.get(true));
        System.out.println(parts.get(false));

        String joined = nums.stream().limit(4).map(Object::toString).collect(Collectors.joining(","));
        System.out.println(joined);

        Optional<Integer> firstOdd = nums.stream().filter(n -> n % 2 == 1).findFirst();
        System.out.println(firstOdd.isPresent());
        System.out.println(firstOdd.get());

        List<Integer> squared = nums.stream().map(n -> n * n).skip(2).limit(3).collect(Collectors.toList());
        System.out.println(squared);

        OptionalDouble avg = IntStream.range(1, 6).average();
        System.out.println(avg.getAsDouble());

        IntStream.rangeClosed(1, 5).forEach(n -> { if (n < 4) System.out.print(n); });
        System.out.println();

        // Optional chains
        Optional<String> empty = Optional.empty();
        System.out.println(empty.orElse("fallback"));
        Optional<String> present = Optional.of("value");
        System.out.println(present.map(String::length).orElse(0));

        // flatMap
        List<List<Integer>> nested = List.of(List.of(1, 2), List.of(3), List.of(4, 5));
        List<Integer> flat = nested.stream().flatMap(List::stream).collect(Collectors.toList());
        System.out.println(flat);

        // toMap
        Map<Integer, String> m = nums.stream().limit(3).collect(Collectors.toMap(n -> n, n -> "v" + n));
        System.out.println(m.get(2));

        // groupingBy
        Map<Integer, List<Integer>> groups = nums.stream().collect(Collectors.groupingBy(n -> n % 3));
        System.out.println(groups.get(1).size());

        // iterate
        List<Integer> it = Stream.iterate(1, n -> n * 2).limit(6).collect(Collectors.toList());
        System.out.println(it);

        // anyMatch / allMatch / noneMatch
        System.out.println(nums.stream().anyMatch(n -> n == 5));
        System.out.println(nums.stream().allMatch(n -> n < 100));
        System.out.println(nums.stream().noneMatch(n -> n < 0));
    }
}
