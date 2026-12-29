// Index.ets
// Main ArkUI entry page hosting the pure-native Ironside XComponent embedder (zero ArkWeb).

import { IronsideHostView } from '@ironside/shell';

@Entry
@Component
struct Index {
  build() {
    Column() {
      IronsideHostView({ registeredAppName: 'daypulse' })
    }
    .width('100%')
    .height('100%')
  }
}
