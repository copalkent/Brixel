import * as React from "react";
import { cva, type VariantProps } from "class-variance-authority";
import { cn } from "../../lib/utils";

const buttonVariants = cva(
  "inline-flex items-center justify-center gap-1.5 whitespace-nowrap rounded-md text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[#52525b] disabled:pointer-events-none disabled:opacity-45 cursor-pointer",
  {
    variants: {
      variant: {
        default: "bg-[#fafafa] text-[#09090b] hover:bg-[#e4e4e7]",
        destructive: "bg-[#ef4444] text-[#fafafa] hover:bg-[#dc2626]",
        outline:
          "border border-[#27272a] bg-[#0f0f12] text-[#fafafa] hover:bg-[#18181b] hover:border-[#3f3f46]",
        secondary: "bg-[#18181b] text-[#fafafa] hover:bg-[#27272a]",
        ghost: "text-[#a1a1aa] hover:bg-[#18181b] hover:text-[#fafafa]",
        link: "text-[#fafafa] underline-offset-4 hover:underline",
      },
      size: {
        default: "h-8 px-3 py-1.5",
        sm: "h-7 rounded-md px-2.5 text-[11px]",
        xs: "h-6 rounded px-2 text-[11px]",
        icon: "h-7 w-7",
      },
    },
    defaultVariants: {
      variant: "default",
      size: "default",
    },
  }
);

export interface ButtonProps
  extends React.ButtonHTMLAttributes<HTMLButtonElement>,
    VariantProps<typeof buttonVariants> {}

export const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(
  ({ className, variant, size, ...props }, ref) => (
    <button
      ref={ref}
      className={cn(buttonVariants({ variant, size, className }))}
      {...props}
    />
  )
);
Button.displayName = "Button";

