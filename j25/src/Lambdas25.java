import java.util.function.Supplier;
import java.util.function.Function;
import java.util.function.BiFunction;
import java.util.function.Predicate;
import java.util.function.IntBinaryOperator;
import java.util.ArrayList;
import java.util.List;

public class Lambdas25 {
    static int apply(int x, int y, IntBinaryOperator op) { return op.applyAsInt(x, y); }
    static <T> T supply(Supplier<T> s) { return s.get(); }
    static List<String> filter(List<String> in, Predicate<String> p) {
        List<String> out = new ArrayList<>();
        for (String s : in) if (p.test(s)) out.add(s);
        return out;
    }

    public static void main(String[] args) {
        Supplier<String> greet = () -> "hi from lambda";
        System.out.println(supply(greet));

        IntBinaryOperator add = (a, b) -> a + b;
        IntBinaryOperator mul = (a, b) -> a * b;
        System.out.println(apply(3, 4, add) + " " + apply(3, 4, mul));

        Function<String, Integer> len = String::length;
        System.out.println(len.apply("lambda"));

        BiFunction<Integer, Integer, Integer> pow = (base, exp) -> {
            int r = 1;
            for (int i = 0; i < exp; i++) r *= base;
            return r;
        };
        System.out.println(pow.apply(2, 10));

        int factor = 7;
        IntBinaryOperator scaled = (a, b) -> (a + b) * factor;
        System.out.println(apply(1, 2, scaled));

        List<String> words = new ArrayList<>();
        words.add("apple"); words.add("fig"); words.add("banana"); words.add("kiwi");
        System.out.println(filter(words, s -> s.length() > 3));
        System.out.println(filter(words, s -> s.startsWith("k")));

        Runnable noop = () -> {};
        noop.run();
        System.out.println("done");
    }
}
