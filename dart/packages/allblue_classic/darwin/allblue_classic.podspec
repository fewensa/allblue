Pod::Spec.new do |s|
  s.name             = 'allblue_classic'
  s.version          = '0.1.0'
  s.summary          = 'ALLBlue Bluetooth Classic (SPP / Apple MFi) transport plugin.'
  s.description      = 'CocoaPods manifest linking ALLBlue.xcframework, ExternalAccessory (iOS), and IOBluetooth (macOS).'
  s.homepage         = 'https://github.com/fewensa/allblue'
  s.license          = { :file => '../LICENSE' }
  s.author           = { 'ALLBlue' => 'https://github.com/fewensa/allblue' }
  s.source           = { :path => '.' }
  s.ios.deployment_target = '13.0'
  s.osx.deployment_target = '12.0'
  s.ios.frameworks   = 'ExternalAccessory'
  s.osx.frameworks   = 'IOBluetooth'
  s.vendored_frameworks = 'Frameworks/ALLBlue.xcframework'
  s.resource_bundles = {
    'allblue_classic_privacy' => ['Resources/PrivacyInfo.xcprivacy']
  }
end
