Pod::Spec.new do |s|
  s.name             = 'allblue_ble'
  s.version          = '0.1.0'
  s.summary          = 'ALLBlue BLE (GATT) transport plugin.'
  s.description      = 'CocoaPods manifest linking ALLBlue.xcframework and CoreBluetooth for allblue_ble.'
  s.homepage         = 'https://github.com/fewensa/allblue'
  s.license          = { :file => '../LICENSE' }
  s.author           = { 'ALLBlue' => 'https://github.com/fewensa/allblue' }
  s.source           = { :path => '.' }
  s.ios.deployment_target = '13.0'
  s.osx.deployment_target = '12.0'
  s.frameworks       = 'CoreBluetooth'
  s.vendored_frameworks = 'Frameworks/ALLBlue.xcframework'
  s.resource_bundles = {
    'allblue_ble_privacy' => ['Resources/PrivacyInfo.xcprivacy']
  }
end
