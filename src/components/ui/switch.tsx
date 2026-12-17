import * as React from "react";
import * as SwitchPrimitives from "@radix-ui/react-switch";
import { cn } from "../../lib/utils";

export const Switch = React.forwardRef<
  React.ComponentRef<typeof SwitchPrimitives.Root>,
  React.ComponentPropsWithoutRef<typeof SwitchPrimitives.Root>
>(({ className, ...props }, ref) => (
  <SwitchPrimitives.Root
    className={cn(
      "peer inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full border border-[#27272a] bg-[#18181b] transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[#52525b] disabled:cursor-not-allowed disabled:opacity-45 data-[state=checked]:border-[#fafafa] data-[state=checked]:bg-[#fafafa]",
      className
    )}
    {...props}
    ref={ref}
  >
    <SwitchPrimitives.Thumb
      className={cn(
        "pointer-events-none block h-3 w-3 rounded-full bg-[#a1a1aa] transition-transform data-[state=checked]:translate-x-[15px] data-[state=checked]:bg-[#09090b] data-[state=unchecked]:translate-x-[2px]"
      )}
    />
  </SwitchPrimitives.Root>
));
Switch.displayName = SwitchPrimitives.Root.displayName;

