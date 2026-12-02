import { buildNative, writeHashModule } from "../../../scripts/native-build.mjs";

writeHashModule();
buildNative("node");
