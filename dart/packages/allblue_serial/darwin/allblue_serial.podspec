Pod::Spec.new do |s|
  s.name             = 'allblue_serial'
  s.version          = '0.1.0'
  s.summary          = 'ALLBlue Serial / UART transport plugin.'
  s.description      = 'CocoaPods manifest linking ALLBlue.xcframework and IOKit for allblue_serial.'
  s.homepage         = 'https://github.com/fewensa/allblue'
  s.license          = { :file => '../LICENSE' }
  s.author           = { 'ALLBlue' => 'https://github.com/fewensa/allblue' }
  s.source           = { :path => '.' }
  s.ios.deployment_target = '13.0'
  s.osx.deployment_target = '12.0'
  s.osx.frameworks   = 'IOKit'
  s.vendored_frameworks = 'Frameworks/ALLBlue.xcframework'
  s.resource_bundles = {
    'allblue_serial_privacy' => ['Resources/PrivacyInfo.xcprivacy']
  }
end
