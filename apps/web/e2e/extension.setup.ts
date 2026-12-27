import { test as setup } from "@playwright/test";
import { buildExtension } from "./extension";

setup("build the extension", () => buildExtension());
