import java.util.function.*;
import java.util.*;

public class Lambdas {
    static int multiplier = 3;

    static int apply(int x, IntUnaryOperator f) {
        return f.applyAsInt(x);
    }

    static String supply(Supplier<String> s) {
        return s.get();
    }

    static boolean test(String s, Predicate<String> p) {
        return p.test(s);
    }

    static int compare2(int a, int b, IntBinaryOperator op) {
        return op.applyAsInt(a, b);
    }

    public static void main(String[] args) {
        // simple lambdas
        System.out.println(apply(5, x -> x * 2));
        System.out.println(apply(5, x -> x + multiplier));
        System.out.println(apply(5, Lambdas::doubleIt));

        // captures
        int base = 100;
        System.out.println(apply(7, x -> x + base));

        // supplier + method ref
        System.out.println(supply(() -> "made-by-lambda"));
        String prefix = "hello-";
        System.out.println(supply(() -> prefix.concat("from-lambda")));

        // predicate + String methods
        System.out.println(test("apple", s -> s.startsWith("ap")));
        System.out.println(test("banana", s -> s.length() > 10));

        // BiFunction-style with two ints
        System.out.println(compare2(10, 3, (a, b) -> a - b));
        System.out.println(compare2(10, 3, Math::max));

        // comparator with lambdas
        List<String> words = new ArrayList<>(List.of("pear", "fig", "watermelon"));
        words.sort((a, b) -> a.length() - b.length());
        System.out.println(words);

        // runnable via lambda
        Runnable r = () -> System.out.println("ran");
        r.run();

        // lambda capturing mutable state via array
        int[] counter = {0};
        Runnable inc = () -> counter[0]++;
        inc.run();
        inc.run();
        inc.run();
        System.out.println(counter[0]);

        // functional interface impl
        interface Op { int f(int a); }
        Op square = a -> a * a;
        System.out.println(square.f(9));

        // method ref to instance method
        String s = "Hello";
        Supplier<String> upper = s::toUpperCase;
        System.out.println(upper.get());

        // chained lambda
        Function<Integer, Integer> add1 = x -> x + 1;
        Function<Integer, Integer> times10 = x -> x * 10;
        System.out.println(add1.andThen(times10).apply(4));
        System.out.println(add1.compose(times10).apply(4));
    }

    static int doubleIt(int x) {
        return x * 2;
    }
}
