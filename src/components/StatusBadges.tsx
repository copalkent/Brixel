import React from "react";
import type { SecuritySeverity } from "../types";
import { Badge } from "./ui/badge";

export const SecurityStatusBadge: React.FC<{
  severity: SecuritySeverity;
  label?: string;
}> = ({ severity, label }) => {
  switch (severity) {
    case "patched":
      return <Badge variant="success">{label || "Secure"}</Badge>;
    case "security_patch_available":
      return <Badge variant="warning">{label || "Update Available"}</Badge>;
    case "critical_cve":
      return <Badge variant="destructive">{label || "Critical CVE"}</Badge>;
    case "end_of_life":
      return <Badge variant="destructive">{label || "End of Life"}</Badge>;
    default:
      return <Badge variant="secondary">{label || "Unchecked"}</Badge>;
  }
};
