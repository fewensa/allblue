# MFi accessory fixture on Linux

Set `ALLBLUE_LIB_DIR` to a full native build. The fixture wrapper supplies a fresh
picker and observer to each consumer process. The first selection cancels, the
second succeeds, and the meter accepts its advertised connection ID and protocol.
For example, after building the TypeScript packages, run:

```sh
tests/sdk-contract/fixtures/with-mfi-accessory.sh node --test ts/packages/node/test/accessory.test.mjs
```

From `dart/packages/allblue_classic`, the equivalent command is
`../../../tests/sdk-contract/fixtures/with-mfi-accessory.sh dart test test/accessory_test.dart`.
Run the Java and Kotlin `ClassicAccessoryTest` classes in separate test processes.
