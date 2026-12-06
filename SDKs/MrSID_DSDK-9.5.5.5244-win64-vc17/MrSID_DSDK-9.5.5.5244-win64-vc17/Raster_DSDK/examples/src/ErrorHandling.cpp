// 
// This code is property of Celartem, Inc dba Extensis.
// Copyright (c) 1995-2023. All rights reserved.
// Use permitted only under license from Extensis.
// 
/* PUBLIC */


// This demonstrates how to handle errors and convert them into strings.

#include "main.h"
#include "support.h"

#include "lt_fileSpec.h"
#include "lt_utilStatusStrings.h"
#include "MrSIDImageReader.h"

LT_USE_NAMESPACE(LizardTech);

LT_STATUS ErrorHandling()
{
   LT_STATUS sts = LT_STS_Uninit;

   // initialize error string system (required for formatted strings)
   TEST_SUCCESS(initializeStatusStrings());

   // make the image reader: we will use an invalid file
   const LTFileSpec fileSpec(INPUT_PATH("meg.hdr"));
   MrSIDImageReader* reader = MrSIDImageReader::create();
   TEST_BOOL(reader != nullptr);

   TEST_FAILURE(reader->initialize(fileSpec));

   // retrieve the formatted string
   const char* str = getLastStatusString(sts);
   TEST_BOOL(strcmp(str,"invalid mrsid file format [50607]")==0);

   // close up the error string system
   TEST_SUCCESS(terminateStatusStrings());

   reader->release();
   reader = nullptr;

   return LT_STS_Success;
}
