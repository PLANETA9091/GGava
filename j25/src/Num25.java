import java.text.DecimalFormat;
import java.text.NumberFormat;
import java.util.Arrays;
import java.util.Locale;

public class Num25 {
    public static void main(String[] a) {
        // exact shape of org.joml.Options static block
        char[] c = new char[10];
        Arrays.fill(c, 'x');
        StringBuffer sb = new StringBuffer(new String(c));
        sb.append(".");
        sb.append("###");
        String pattern = sb.toString();
        DecimalFormat df = new DecimalFormat(pattern);
        NumberFormat nf = NumberFormat.getNumberInstance(Locale.getDefault());
        nf.setGroupingUsed(false);
        System.out.println("pattern=" + pattern);
        System.out.println("df.format=" + df.format(3.14159));
        System.out.println("nf.format=" + nf.format(3.14159));
        System.out.println("done");
    }
}
