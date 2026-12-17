import * as React from "react";
import { cva, type VariantProps } from "class-variance-authority";
import { cn } from "../../lib/utils";

const badgeVariants = cva(
  "inline-flex items-center gap-1 rounded-md border px-1.5 py-0.5 text-[10px] font-medium transition-colors",
  {
    variants: {
      variant: {
        default: "border-transparent bg-[#fafafa] text-[#09090b]",
        secondary: "border-[#27272a] bg-[#18181b] text-[#a1a1aa]",
        outline: "border-[#27272a] bg-transparent text-[#fafafa]",
        warning: "border-[#f59e0b]/40 bg-transparent text-[#f59e0b]",
        destructive: "border-[#ef4444]/40 bg-[#ef4444]/10 text-[#ef4444]",
        success: "border-[#22c55e]/40 bg-transparent text-[#22c55e]",
      },
    },
    defaultVariants: {
      variant: "outline",
    },
  }
);

export interface BadgeProps
  extends React.HTMLAttributes<HTMLSpanElement>,
    VariantProps<typeof badgeVariants> {}

export function Badge({ className, variant, ...props }: BadgeProps) {
  return <span className={cn(badgeVariants({ variant }), className)} {...props} />;
}

