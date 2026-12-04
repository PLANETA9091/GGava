import java.util.Locale;

public class Loc25 {
    public static void main(String[] a) {
        System.out.println(Locale.getDefault());
        System.out.println(Locale.getDefault(Locale.Category.FORMAT));
        System.out.println(String.format("%.2f", 3.14159));
        System.out.println(String.format("%,d", 1234567));
        System.out.println(new Locale("en", "US").getDisplayName());
        System.out.println(Locale.GERMANY.getCountry());
        System.out.println(Locale.getDefault().getLanguage());
    }
}
