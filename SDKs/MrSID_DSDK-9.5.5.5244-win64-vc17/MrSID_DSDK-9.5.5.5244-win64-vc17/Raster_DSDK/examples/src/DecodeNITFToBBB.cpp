// 
// This code is property of Celartem, Inc dba Extensis.
// Copyright (c) 1995-2023. All rights reserved.
// Use permitted only under license from Extensis.
// 
/* PUBLIC */


// This demonstrates how to decode a scene from a NITF file to a
// BBB (raw) file.  Note the use of the NITFReaderManager class.

#include "main.h"
#include "support.h"

#include "lt_fileSpec.h"
#include "lti_scene.h"
#include "NITFReaderManager.h"
#include "lti_bbbImageWriter.h"

LT_USE_NAMESPACE(LizardTech);

LT_STATUS DecodeNITFToBBB()
{
   LT_STATUS sts = LT_STS_Uninit;

   // make the image reader
   const LTFileSpec fileSpec(INPUT_PATH("meg.ntf"));
   NITFReaderManager *manager = NITFReaderManager::create();
   TEST_BOOL(manager != nullptr);

   TEST_SUCCESS(manager->initialize(fileSpec));

   LTIImageStage *reader = nullptr;
   TEST_SUCCESS(manager->createImageStage(0, reader)); // first image segment
   TEST_BOOL(reader != nullptr);

   // make the BBB writer
   LTIBBBImageWriter writer;
   TEST_SUCCESS(writer.initialize(reader));

   // set up the output file
   TEST_SUCCESS(writer.setOutputFileSpec(OUTPUT_PATH("meg.bip")));
   
   // we will decode the whole image
   const LTIScene scene(0, 0, 640, 480, 1.0);

   // write the scene to the file   
   TEST_SUCCESS(writer.write(scene));

   // verify we got the right output
   TEST_BOOL(Compare(OUTPUT_PATH("meg.bip"), INPUT_PATH("meg.bip")));
   Remove(OUTPUT_PATH("meg.bip"));
   Remove(OUTPUT_PATH("meg.hdr"));

   reader->release();
   reader = nullptr;

   manager->release();
   manager = nullptr;
   
   return LT_STS_Success;
}
