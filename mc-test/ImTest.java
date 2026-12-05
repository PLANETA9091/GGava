import it.unimi.dsi.fastutil.doubles.DoubleArrayList;
import net.minecraft.world.phys.shapes.IndirectMerger;

public class ImTest {
    static void run(String name, double[] a, double[] b, boolean f1, boolean f2) {
        DoubleArrayList la = new DoubleArrayList();
        for (double v : a) la.add(v);
        DoubleArrayList lb = new DoubleArrayList();
        for (double v : b) lb.add(v);
        IndirectMerger m = new IndirectMerger(la, lb, f1, f2);
        StringBuilder sb = new StringBuilder();
        sb.append(name).append(" len=").append(m.size());
        it.unimi.dsi.fastutil.doubles.DoubleList list = m.getList();
        sb.append(" vals=");
        for (int i = 0; i < list.size(); i++) sb.append(String.format("%.10f,", list.getDouble(i)));
        sb.append(" pairs=");
        m.forMergedIndexes((fi, si, i) -> { sb.append("(").append(fi).append(",").append(si).append(")"); return true; });
        System.out.println(sb);
    }

    public static void main(String[] args) {
        run("t1-identical", new double[]{0, 1, 2}, new double[]{0, 1, 2}, true, true);
        run("t2-interleave", new double[]{0, 0.5, 1, 1.5, 2}, new double[]{0.25, 0.75, 1.25, 1.75}, true, true);
        run("t3-empty-first", new double[]{}, new double[]{0, 1}, true, true);
        run("t4-empty-second", new double[]{0, 1}, new double[]{}, true, true);
        run("t5-both-empty", new double[]{}, new double[]{}, true, true);
        run("t6-eps-dup", new double[]{0.3, 0.7}, new double[]{0.3 + 5e-8, 0.7 + 5e-8}, true, true);
        run("t7-flags-false-false", new double[]{0, 0.5, 1}, new double[]{0.5, 1}, false, false);
        run("t8-flags-true-false", new double[]{0, 0.5, 1}, new double[]{0.5, 1}, true, false);
        run("t9-flags-false-true", new double[]{0, 0.5, 1}, new double[]{0.5, 1}, false, true);
        run("t10-single", new double[]{1.0}, new double[]{1.0}, true, true);
        run("t11-first-shorter", new double[]{0.5}, new double[]{0, 0.5, 1, 2}, true, true);
        run("t12-precise", new double[]{0.0, 0.1, 0.2, 0.3}, new double[]{0.05, 0.15, 0.25, 0.35}, true, true);
        run("t13-nan-first", new double[]{Double.NaN, 1}, new double[]{0.5}, true, true);
    }
}
