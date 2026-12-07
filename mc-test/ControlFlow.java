public class ControlFlow {
    public static void main(String[] args) {
        // classic switch
        for (int d = 1; d <= 4; d++) {
            switch (d) {
                case 1:
                case 2:
                    System.out.println("low " + d);
                    break;
                case 3:
                    System.out.println("mid");
                    break;
                default:
                    System.out.println("high " + d);
            }
        }

        // switch with fallthrough counting
        int hits = 0;
        switch (5) {
            case 1: hits++;
            case 5: hits++;
            case 6: hits++;
            default: hits++;
        }
        System.out.println(hits);

        // string switch
        String cmd = "stop";
        switch (cmd) {
            case "start": System.out.println("starting"); break;
            case "stop": System.out.println("stopping"); break;
            default: System.out.println("unknown");
        }
        switch (cmd) {
            case "x": System.out.println("x"); break;
            default: System.out.println("none");
        }

        // ternaries + boolean logic
        int v = 10;
        String label = v < 5 ? "small" : v < 15 ? "medium" : "large";
        System.out.println(label);
        boolean t = v > 0 && v % 2 == 0 || v == 100;
        System.out.println(t);
        System.out.println(!(v > 0));

        // labeled break/continue
        outer:
        for (int i = 0; i < 3; i++) {
            for (int j = 0; j < 3; j++) {
                if (i * j == 2) break outer;
                if (j == 1) continue outer;
                System.out.println(i + "," + j);
            }
        }

        // do-while
        int n = 0;
        do {
            n++;
        } while (n < 4);
        System.out.println(n);
        do {
            n++;
        } while (false);
        System.out.println(n);

        // while with complex condition
        int a = 0, b = 10;
        while (a < b && b > 5) {
            a += 3;
            b -= 2;
        }
        System.out.println(a + ":" + b);

        // if/else chains
        int score = 77;
        String grade;
        if (score >= 90) grade = "A";
        else if (score >= 80) grade = "B";
        else if (score >= 70) grade = "C";
        else grade = "F";
        System.out.println(grade);

        // switch expressions with yield
        int code = switch (score / 10) {
            case 10, 9 -> 4;
            case 8 -> 3;
            case 7 -> { yield 2; }
            default -> 0;
        };
        System.out.println(code);

        // nested ternary in println
        System.out.println(score % 2 == 0 ? "even" : "odd");
    }
}
