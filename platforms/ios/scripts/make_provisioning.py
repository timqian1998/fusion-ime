#!/usr/bin/env python3
"""Generate a disposable Xcode project for iOS development profiles."""

import argparse
import json
import os
from pathlib import Path
import plistlib
import shutil
import tempfile

from sign_device import APP_GROUP, GROUP_ENTITLEMENT, SOURCE_BUNDLES, TEAM_ID


def openstep(value, depth=0):
    """Serialize the dictionaries, lists, and scalars used in a pbxproj."""
    indent = "\t" * depth
    if isinstance(value, dict):
        return "{\n" + "".join(
            f"{indent}\t{json.dumps(key)} = {openstep(item, depth + 1)};\n"
            for key, item in value.items()
        ) + indent + "}"
    if isinstance(value, list):
        return "(" + ", ".join(openstep(item, depth) for item in value) + ")"
    return json.dumps(value)


def generate(directory, team):
    project = directory / "FusionProvisioning.xcodeproj"
    schemes = project / "xcshareddata" / "xcschemes"
    schemes.mkdir(parents=True)
    objects = {}

    def add(isa, **fields):
        identifier = f"{len(objects) + 1:024X}"
        objects[identifier] = {"isa": isa, **fields}
        return identifier

    def configuration(settings):
        debug = add("XCBuildConfiguration", name="Debug", buildSettings=settings)
        return add("XCConfigurationList", buildConfigurations=[debug],
                   defaultConfigurationIsVisible=0, defaultConfigurationName="Debug")

    def source(name):
        return add("PBXFileReference", path=name, lastKnownFileType="sourcecode.swift",
                   sourceTree="<group>")

    def product(name, file_type):
        return add("PBXFileReference", path=name, explicitFileType=file_type,
                   sourceTree="BUILT_PRODUCTS_DIR", includeInIndex=0)

    app_source = source("app.swift")
    keyboard_source = source("keyboard.swift")
    app_product = product("FusionIME.app", "wrapper.application")
    keyboard_product = product("FusionKeyboard.appex", "wrapper.app-extension")
    products = add("PBXGroup", name="Products", sourceTree="<group>",
                   children=[app_product, keyboard_product])
    root_group = add("PBXGroup", sourceTree="<group>", children=[app_source, keyboard_source, products])
    root = add("PBXProject", mainGroup=root_group, productRefGroup=products,
               buildConfigurationList=configuration({
                   "SDKROOT": "iphoneos",
                   "IPHONEOS_DEPLOYMENT_TARGET": "17.0",
                   "TARGETED_DEVICE_FAMILY": "1,2",
                   "SWIFT_VERSION": "5.0",
                   "ALWAYS_SEARCH_USER_PATHS": "NO",
               }), compatibilityVersion="Xcode 14.0", developmentRegion="en", knownRegions=["en", "Base"],
               projectDirPath="", projectRoot="")

    def target(kind, name, product_type, product_ref, source_ref, *, phases=(), dependencies=()):
        plist = SOURCE_BUNDLES[kind]
        with plist.open("rb") as stream:
            info = plistlib.load(stream)
        del info["UIDeviceFamily"]  # Xcode writes this from TARGETED_DEVICE_FAMILY.
        (directory / f"{kind}-info.plist").write_bytes(plistlib.dumps(info))
        (directory / f"{kind}.entitlements").write_bytes(plistlib.dumps({GROUP_ENTITLEMENT: [APP_GROUP]}))
        source_build = add("PBXBuildFile", fileRef=source_ref)
        sources = add("PBXSourcesBuildPhase", buildActionMask=2147483647, files=[source_build],
                      runOnlyForDeploymentPostprocessing=0)
        settings = {
            "PRODUCT_NAME": name,
            "PRODUCT_BUNDLE_IDENTIFIER": info["CFBundleIdentifier"],
            "INFOPLIST_FILE": f"{kind}-info.plist",
            "CODE_SIGN_ENTITLEMENTS": f"{kind}.entitlements",
            "CODE_SIGN_STYLE": "Automatic",
            "DEVELOPMENT_TEAM": team,
            "REGISTER_APP_GROUPS": "YES",
        }
        if kind == "keyboard":
            settings.update(APPLICATION_EXTENSION_API_ONLY="YES", SKIP_INSTALL="YES")
        return add("PBXNativeTarget", name=name, productName=name, productReference=product_ref,
                   productType=f"com.apple.product-type.{product_type}",
                   buildConfigurationList=configuration(settings), buildPhases=[sources, *phases],
                   buildRules=[], dependencies=list(dependencies))

    keyboard = target("keyboard", "FusionKeyboard", "app-extension", keyboard_product, keyboard_source)
    proxy = add("PBXContainerItemProxy", containerPortal=root, proxyType=1,
                remoteGlobalIDString=keyboard, remoteInfo="FusionKeyboard")
    dependency = add("PBXTargetDependency", target=keyboard, targetProxy=proxy)
    embedded = add("PBXBuildFile", fileRef=keyboard_product, settings={"ATTRIBUTES": ["RemoveHeadersOnCopy"]})
    embed = add("PBXCopyFilesBuildPhase", name="Embed App Extensions", buildActionMask=2147483647,
                dstPath="", dstSubfolderSpec=13, files=[embedded], runOnlyForDeploymentPostprocessing=0)
    app = target("app", "FusionIME", "application", app_product, app_source,
                 phases=[embed], dependencies=[dependency])
    objects[root]["targets"] = [app, keyboard]
    objects[root]["attributes"] = {"TargetAttributes": {
        identifier: {"SystemCapabilities": {"com.apple.ApplicationGroups.iOS": {"enabled": 1}}}
        for identifier in (app, keyboard)
    }}

    project_data = {"archiveVersion": 1, "classes": {}, "objectVersion": 56,
                    "objects": objects, "rootObject": root}
    (project / "project.pbxproj").write_text("// !$*UTF8*$!\n" + openstep(project_data) + "\n", encoding="utf-8")
    (schemes / "FusionIME.xcscheme").write_text(f"""<?xml version="1.0" encoding="UTF-8"?>
<Scheme version="1.7">
  <BuildAction parallelizeBuildables="YES" buildImplicitDependencies="YES">
    <BuildActionEntries>
      <BuildActionEntry buildForTesting="NO" buildForRunning="YES"
                        buildForProfiling="NO" buildForArchiving="NO" buildForAnalyzing="YES">
        <BuildableReference BuildableIdentifier="primary" BlueprintIdentifier="{app}"
                            BuildableName="FusionIME.app" BlueprintName="FusionIME"
                            ReferencedContainer="container:{project.name}"/>
      </BuildActionEntry>
    </BuildActionEntries>
  </BuildAction>
  <LaunchAction buildConfiguration="Debug"/>
</Scheme>
""", encoding="utf-8")
    (directory / "app.swift").write_text("""import UIKit

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {}
""", encoding="utf-8")
    (directory / "keyboard.swift").write_text("""import UIKit

@objc(FusionKeyboardController)
final class KeyboardController: UIInputViewController {}
""", encoding="utf-8")
    return project


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--team", required=True, help="Apple Developer Team ID")
    args = parser.parse_args()
    if not TEAM_ID.fullmatch(args.team):
        parser.error("--team must be a 10-character Apple Developer Team ID")
    home = os.environ.get("FUSION_IME_HOME")
    if not home:
        parser.error("load . scripts/env.sh first")
    root = Path(home).resolve() / "ios-provisioning"
    root.mkdir(parents=True, exist_ok=True)
    directory = Path(tempfile.mkdtemp(prefix="stub-", dir=root))
    try:
        print(generate(directory, args.team))
    except Exception:
        shutil.rmtree(directory)
        raise


if __name__ == "__main__":
    main()
