import java.util.regex.Pattern;
import java.util.regex.Matcher;
import java.util.List;
import java.util.ArrayList;

public class Regex25 {
    public static void main(String[] args) {
        String input = "alice 30, bob 25, carol 41";
        Matcher m = Pattern.compile("(\\w+) (\\d+)").matcher(input);
        while (m.find()) {
            System.out.println(m.group() + " | name=" + m.group(1) + " age=" + m.group(2));
        }

        System.out.println("replaceAll: " + input.replaceAll("(\\w+) (\\d+)", "$1/$2"));
        System.out.println("replaceFirst: " + input.replaceFirst("\\d+", "XX"));

        String csv = "apple,banana,,cherry,";
        String[] parts = csv.split(",");
        System.out.println("split=" + parts.length + " first=" + parts[0]);
        for (String p : parts) System.out.print("<" + p + "> ");
        System.out.println();

        System.out.println("digits: " + "abc123def456".replaceAll("\\d+", "#"));
        System.out.println("matches: " + "hello42".matches("[a-z]+\\d+"));
        System.out.println("matches2: " + "HELLO".matches("[a-z]+"));

        System.out.println(Pattern.matches("\\d{3}-\\d{4}", "555-1234"));
        System.out.println(Pattern.matches("\\d{3}-\\d{4}", "55-12345"));

        String alt = "cat dog bird".replaceAll("cat|dog", "pet");
        System.out.println(alt);

        System.out.println("groups: " + "John Smith".replaceFirst("(\\w+) (\\w+)", "$2, $1"));

        List<String> words = new ArrayList<>();
        words.add("one1"); words.add("two"); words.add("three3");
        words.removeIf(w -> w.matches(".*\\d.*"));
        System.out.println(words);
    }
}
