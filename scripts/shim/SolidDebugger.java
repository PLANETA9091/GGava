package net.minecraft.world.level.block.state;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.core.Holder;
import net.minecraft.world.level.block.Block;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

public final class SolidDebugger {
   private static final Logger LOGGER = LoggerFactory.getLogger(SolidDebugger.class);
   // Single-threaded boot: a plain static replaces ScopedValue (the engine's
   // ScopedValue.Snapshot.find loop does not terminate here).
   private static SolidDebugger ACTIVE;
   private final Map<Holder<Block>, Reason> reasonByBlock = new LinkedHashMap<>();

   private SolidDebugger() { }

   public static boolean logAndGet(Holder<Block> block, Reason reason) {
      SolidDebugger db = ACTIVE;
      if (db == null) {
         return reason.causesSolid;
      }
      Reason existing = db.reasonByBlock.putIfAbsent(block, reason);
      if (existing != null && existing.causesSolid != reason.causesSolid) {
         LOGGER.debug("Block {} has multiple values for solid. Existing: {} ({}) New: {} ({})",
            block, existing.causesSolid, existing.message, reason.causesSolid, reason.message);
      }
      return reason.causesSolid;
   }

   public void dump() {
      Map<Boolean, List<String>> grouped = new LinkedHashMap<>();
      for (Map.Entry<Holder<Block>, Reason> e : reasonByBlock.entrySet()) {
         grouped.computeIfAbsent(e.getValue().causesSolid, k -> new ArrayList<>())
            .add(e.getKey().getRegisteredName() + " " + (e.getValue().causesSolid ? "solid" : "not solid") + ": " + e.getValue().message);
      }
      grouped.forEach((solid, list) -> LOGGER.debug("{}: {}", solid ? "solid" : "not solid", list));
   }

   public static void runAndDump(Runnable r) {
      if (!net.minecraft.SharedConstants.DEBUG_CALCULATE_SOLID) {
         r.run();
         return;
      }
      ACTIVE = new SolidDebugger();
      try {
         r.run();
      } finally {
         SolidDebugger db = ACTIVE;
         ACTIVE = null;
         if (db != null) {
            db.dump();
         }
      }
   }

   public enum Reason {
      FORCE_SOLID_ON(true, "forceSolidOn called on properties"),
      LARGE_ENOUGH_COLLISION_SHAPE(true, "collision shape bounds size is large enough"),
      HIGH_ENOUGH_COLLISION_SHAPE(true, "collision shape bounds are higher than 1"),
      FORCE_SOLID_OFF(false, "forceSolidOff called on properties"),
      NULL_CACHE(false, "cache is null"),
      EMPTY_COLLISION_SHAPE(false, "collision shape is empty"),
      FALLTHROUGH(false, "fallthrough");

      public final boolean causesSolid;
      public final String message;

      private Reason(boolean causesSolid, String message) {
         this.causesSolid = causesSolid;
         this.message = message;
      }
   }
}
