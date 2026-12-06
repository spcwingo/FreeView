// 
// This code is property of Celartem, Inc dba Extensis.
// Copyright (c) 1995-2023. All rights reserved.
// Use permitted only under license from Extensis.
// 
/* PUBLIC */


// This demonstrates how to get the properties of a PointSource

#include "main.h"

#include "lidar/MG4PointReader.h"

LT_USE_LIDAR_NAMESPACE

static void dumpHeaderInfo(const PointSource *pointSource)
{
   printf("   Number of Points:  %llu\n", pointSource->getNumPoints());

   const Bounds &b = pointSource->getBounds();
   printf("   Bounds Min:        %f %f %f\n", b.x.min, b.y.min, b.z.min);
   printf("   Bounds Max:        %f %f %f\n", b.x.max, b.y.max, b.z.max);

   if(pointSource->getScale() != nullptr)
   {
      const double *s = pointSource->getScale();
      printf("   Scale:             %g %g %g\n", s[0], s[1], s[2]);
   }
   else
      printf("   Scale:             None\n");

   if(pointSource->getOffset() != nullptr)
   {
      const double *o = pointSource->getOffset();
      printf("   Offset:            %f %f %f\n", o[0], o[1], o[2]);
   }
   else
      printf("   Offset:            None\n");

   {
      size_t numChannels = pointSource->getNumChannels();
      const PointInfo &pointInfo = pointSource->getPointInfo();
      printf("   Supported Fields:  ");
      for(size_t i = 0; i < numChannels; i += 1)
      printf(" %s", pointInfo.getChannel(i).getName());
      printf("\n");
   }

   if(pointSource->getWKT() != nullptr)
      printf("   WKT:               %s\n", pointSource->getWKT());
   else
      printf("   WKT:               None\n");
}

static void dumpMetadata(const Metadata &metadata)
{
   size_t numRecords = metadata.getNumRecords();
   if(numRecords != 0)
   {
      printf("   Metadata:          %lu\n", numRecords);
      for(size_t i = 0; i < numRecords; i += 1)
      {
         const char *key = nullptr;
         const char *description = nullptr;
         MetadataDataType datatype;
         const void *value = nullptr;
         size_t length = 0;

         metadata.get(i, key, description, datatype, value, length);
         if(description == nullptr)
            printf("      %s:\n", key);
         else
            printf("      %s (%s):\n", key, description);

         switch(datatype)
         {
            case METADATA_DATATYPE_STRING:
               printf("         '%s'\n", static_cast<const char *>(value));
               break;
            case METADATA_DATATYPE_REAL_ARRAY:
            {
               const double *d = static_cast<const double *>(value);
               printf("         {");
               for(size_t j = 0; j < length; j += 1)
                  printf(" %f", d[j]);
               printf(" }\n");
            }
            break;
            case METADATA_DATATYPE_BLOB:
               printf("         (blob of %lu bytes)\n", length);
               break;
            default:
               ;// empty
         }
      } 
   }
   else
      printf("   Metadata:          None\n");
}


void DumpMG4Info()
{
   MG4PointReader *reader = nullptr;
   try
   {
      // open a MG4 file
      reader = MG4PointReader::create();
      reader->init(INPUT_PATH("Tetons_200k.las.sid"));

      printf("   File Format:       %s\n", reader->getFileFormatString());
      dumpHeaderInfo(reader);

      Metadata metadata;
      reader->loadMetadata(metadata, false);
      dumpMetadata(metadata);

      RELEASE(reader);
   }
   catch(...)
   {
      RELEASE(reader);
      throw;
   }
}
